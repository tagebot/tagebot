//! Bot reception transitions against SQLite and a fake Telegram API.
use crate::http_reqwest::ReqwestHttpClient;
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tagebot_core::api::bots::{create_bot, reception_status, set_webhook, sync_commands, sync_profile, update_bot, CreateBotReq, SetWebhookReq, UpdateBotReq};
use tagebot_core::api::middleware::AuthUser;
use tagebot_core::crypto::{encrypt_aes_gcm, JwtClaims};
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::models::BotRecord;
use tagebot_core::state::AppState;
use tagebot_core::traits::HttpClient;
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram { calls: Mutex<Vec<(String, Value)>>, succeed: Mutex<bool> }

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let method = url.rsplit('/').next().unwrap().to_string();
        self.calls.lock().unwrap().push((method.clone(), body.clone()));
        match method.as_str() {
            "getMe" => Ok(json!({"ok":true,"result":{"id":if url.contains("botfixture-token/") {99} else {42},"is_bot":true,"first_name":"Test","username":"testbot"}})),
            "getUpdates" => Ok(json!({"ok":true,"result":[]})),
            "getWebhookInfo" => Ok(json!({"ok":true,"result":{"url":"https://example.invalid/api/webhook/bot","pending_update_count":3,"last_error_date":42,"last_error_message":"delivery failed","allowed_updates":["message","my_chat_member"]}})),
            "getChat" => Ok(json!({"ok":true,"result":{"id":-1000000000001_i64,"type":"supergroup","title":"Test","accent_color_id":0}})),
            _ => Ok(json!({"ok":true,"result":*self.succeed.lock().unwrap()})),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected request".into())) }
}

#[tokio::test]
async fn reception_status_requires_owner_and_reports_telegram_delivery_state() {
    let (state, http, path) = fixture().await;
    let mut outsider = auth(); outsider.0.role = "tenant_admin".into(); outsider.0.sub = "other".into();
    assert!(matches!(reception_status(State(state.clone()), outsider, Path("bot".into())).await, Err(AppError::Forbidden(_))));
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method == "getWebhookInfo"));
    let Json(result) = reception_status(State(state.clone()), auth(), Path("bot".into())).await.unwrap();
    assert_eq!(result["mode"], "webhook");
    assert_eq!(result["webhook_configured"], true);
    assert_eq!(result["webhook_matches"], true);
    assert_eq!(result["pending_update_count"], 3);
    assert_eq!(result["last_error_message"], "delivery failed");
    assert!(result.get("token").is_none() && result.get("webhook_url").is_none());
    let mut bot = state.storage.get_bot("bot").await.unwrap().unwrap();
    bot.mode = "polling".into();
    state.storage.update_bot(&bot).await.unwrap();
    let Json(polling) = reception_status(State(state.clone()), auth(), Path("bot".into())).await.unwrap();
    assert_eq!(polling["webhook_matches"], false);
    drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn invalid_webhook_addresses_are_rejected_before_contacting_telegram() {
    let (state, http, path) = fixture().await;
    for base in ["http://example.com", "https://localhost", "https://example.com:8080", "https://user@example.com", "https://example.com/?token=x"] {
        let req = SetWebhookReq { public_base_url:Some(base.into()) };
        assert!(matches!(set_webhook(State(state.clone()), auth(), Path("bot".into()), Json(req)).await, Err(AppError::BadRequest(_))), "{base}");
    }
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method == "setWebhook"));
    drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn profile_sync_repairs_unverified_identity_and_rejects_duplicates() {
    let (state, _http, path) = fixture().await;
    let mut bot = state.storage.get_bot("bot").await.unwrap().unwrap();
    bot.tg_bot_id = 0; bot.username.clear();
    state.storage.update_bot(&bot).await.unwrap();
    let mut outsider = auth(); outsider.0.role = "tenant_admin".into(); outsider.0.sub = "other".into();
    assert!(matches!(sync_profile(State(state.clone()), outsider, Path("bot".into())).await, Err(AppError::Forbidden(_))));
    let _ = sync_profile(State(state.clone()), auth(), Path("bot".into())).await.unwrap();
    let refreshed = state.storage.get_bot("bot").await.unwrap().unwrap();
    assert_eq!(refreshed.tg_bot_id, 42);
    assert_eq!(refreshed.username, "testbot");
    let mut duplicate = refreshed.clone(); duplicate.id = "second".into();
    assert!(state.storage.create_bot(&duplicate).await.is_err());
    duplicate.tg_bot_id = 0;
    state.storage.create_bot(&duplicate).await.unwrap();
    assert!(matches!(sync_profile(State(state.clone()), auth(), Path("second".into())).await, Err(AppError::Conflict(_))));
    drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn profile_sync_preserves_parallel_config_and_rejects_changed_token() {
    use tokio::sync::Semaphore;
    struct PausedTelegram { started: Semaphore, resume: Semaphore }
    #[async_trait]
    impl HttpClient for PausedTelegram {
        async fn post_json(&self, url: &str, _: &Value) -> AppResult<Value> {
            assert!(url.ends_with("/getMe"));
            self.started.add_permits(1);
            self.resume.acquire().await.unwrap().forget();
            Ok(json!({"ok":true,"result":{"id":42,"is_bot":true,"first_name":"Test","username":"fresh_bot"}}))
        }
        async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected request".into())) }
    }
    let (mut state, _http, path) = fixture().await;
    let paused = Arc::new(PausedTelegram {started:Semaphore::new(0), resume:Semaphore::new(0)});
    state.http = paused.clone();
    let mut before = state.storage.get_bot("bot").await.unwrap().unwrap();
    before.tg_bot_id = 0; before.username.clear();
    state.storage.update_bot(&before).await.unwrap();
    let request_state = state.clone();
    let task = tokio::spawn(async move { sync_profile(State(request_state), auth(), Path("bot".into())).await });
    paused.started.acquire().await.unwrap().forget();
    let mut edit = state.storage.get_bot("bot").await.unwrap().unwrap();
    edit.name = "edited name".into(); edit.mode = "polling".into(); edit.webhook_url.clear();
    state.storage.update_bot(&edit).await.unwrap();
    paused.resume.add_permits(1);
    let _ = task.await.unwrap().unwrap();
    let after = state.storage.get_bot("bot").await.unwrap().unwrap();
    assert_eq!((after.name.as_str(), after.mode.as_str(), after.webhook_url.as_str()), ("edited name", "polling", ""));
    assert_eq!((after.tg_bot_id, after.username.as_str()), (42, "fresh_bot"));

    let request_state = state.clone();
    let task = tokio::spawn(async move { sync_profile(State(request_state), auth(), Path("bot".into())).await });
    paused.started.acquire().await.unwrap().forget();
    let mut edit = state.storage.get_bot("bot").await.unwrap().unwrap();
    edit.token_encrypted = encrypt_aes_gcm(&state.app_secret, "rotated-token").unwrap();
    state.storage.update_bot(&edit).await.unwrap();
    paused.resume.add_permits(1);
    assert!(matches!(task.await.unwrap(), Err(AppError::Conflict(_))));
    let after = state.storage.get_bot("bot").await.unwrap().unwrap();
    assert_eq!(after.token_encrypted, edit.token_encrypted);
    assert_eq!((after.tg_bot_id, after.username.as_str()), (42, "fresh_bot"));
    drop(state); let _ = std::fs::remove_file(path);
}

fn auth() -> AuthUser { AuthUser(JwtClaims { sub:"owner".into(), username:"owner".into(), role:"super_admin".into(), exp:9999999999, iat:1, account_version:Some(1) }) }
fn update(mode: Option<&str>) -> UpdateBotReq { UpdateBotReq { name:None, token:None, mode:mode.map(str::to_owned), is_active:None } }

async fn fixture() -> (AppState, Arc<FakeTelegram>, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("tagebot-reception-{}.sqlite", Uuid::new_v4()));
    let repo = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let http = Arc::new(FakeTelegram::default());
    let state = AppState { storage:repo, http:http.clone(), app_secret:"test-only-secret".into(), public_url:"https://example.invalid".into() };
    let bot = BotRecord { id:"bot".into(), owner_user_id:"owner".into(), name:"Test".into(), username:"testbot".into(), tg_bot_id:42,
        token_encrypted:encrypt_aes_gcm(&state.app_secret,"test-token").unwrap(), webhook_secret:"webhook-secret".into(),
        webhook_url:"https://example.invalid/api/webhook/bot".into(), mode:"webhook".into(), is_active:true, last_error:None, created_at:1, updated_at:1 };
    state.storage.create_bot(&bot).await.unwrap();
    (state, http, path)
}

#[tokio::test]
async fn mode_changes_are_confirmed_before_saving_and_preserve_pending_updates() {
    let (state, http, path) = fixture().await;
    let result = update_bot(State(state.clone()), auth(), Path("bot".into()), Json(update(Some("polling")))).await;
    assert!(result.is_err());
    assert_eq!(state.storage.get_bot("bot").await.unwrap().unwrap().mode, "webhook");
    assert_eq!(http.calls.lock().unwrap()[0].1["drop_pending_updates"], false);
    *http.succeed.lock().unwrap() = true;
    let _ = update_bot(State(state.clone()), auth(), Path("bot".into()), Json(update(Some("polling")))).await.unwrap();
    let bot = state.storage.get_bot("bot").await.unwrap().unwrap();
    assert_eq!(bot.mode, "polling");
    assert_eq!(bot.webhook_url, "");
    let switching_back = update_bot(State(state.clone()), auth(), Path("bot".into()), Json(update(Some("webhook")))).await;
    assert!(switching_back.is_err());
    assert_eq!(state.storage.get_bot("bot").await.unwrap().unwrap().mode, "polling");
    drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn telegram_false_never_reports_webhook_or_commands_as_success() {
    let (state, http, path) = fixture().await;
    let request = SetWebhookReq { public_base_url:Some("https://new.example.invalid".into()) };
    assert!(set_webhook(State(state.clone()), auth(), Path("bot".into()), Json(request)).await.is_err());
    assert_eq!(state.storage.get_bot("bot").await.unwrap().unwrap().webhook_url, "https://example.invalid/api/webhook/bot");
    assert!(sync_commands(State(state.clone()), auth(), Path("bot".into())).await.is_err());
    *http.succeed.lock().unwrap() = true;
    let _ = set_webhook(State(state.clone()), auth(), Path("bot".into()), Json(SetWebhookReq { public_base_url:Some("https://new.example.invalid".into()) })).await.unwrap();
    assert_eq!(state.storage.get_bot("bot").await.unwrap().unwrap().webhook_url, "https://new.example.invalid/api/webhook/bot");
    let calls = http.calls.lock().unwrap();
    let commands=&calls.iter().find(|(method,_)|method=="setMyCommands").unwrap().1["commands"];
    assert!(commands.as_array().unwrap().iter().all(|command|command["is_ephemeral"]==true));
    assert!(commands.as_array().unwrap().iter().any(|command|command["command"]=="hb"));
    let payload = &calls.iter().find(|(method,_)| method == "setWebhook").unwrap().1;
    for wanted in ["message", "callback_query", "chat_member", "my_chat_member", "chat_join_request"] {
        assert!(payload["allowed_updates"].as_array().unwrap().iter().any(|item| item == wanted));
    }
    drop(calls); drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn webhook_creation_registers_after_persisting_and_reports_partial_failure() {
    let (state, http, path) = fixture().await;
    let req = || CreateBotReq { name:"Other".into(), token:"fixture-token".into(), mode:"webhook".into(), skip_verify:false, public_base_url:Some("https://new.example.invalid".into()) };
    // A failed registration leaves an accessible bot for a safe manual retry.
    let Json(result) = create_bot(State(state.clone()), auth(), Json(req())).await.unwrap();
    assert_eq!(result["webhook_setup"], "failed");
    let id = result["bot"]["id"].as_str().unwrap().to_owned();
    assert!(state.storage.get_bot(&id).await.unwrap().unwrap().webhook_url.is_empty());
    *http.succeed.lock().unwrap() = true;
    let Json(retry) = set_webhook(State(state.clone()), auth(), Path(id.clone()), Json(SetWebhookReq { public_base_url:Some("https://new.example.invalid".into()) })).await.unwrap();
    assert_eq!(retry["webhook_url"], format!("https://new.example.invalid/api/webhook/{id}"));
    assert_eq!(state.storage.get_bot(&id).await.unwrap().unwrap().mode, "webhook");
    drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn webhook_creation_validates_url_and_registers_without_losing_pending_updates() {
    let (state, http, path) = fixture().await;
    *http.succeed.lock().unwrap() = true;
    let mut request = CreateBotReq { name:"Other".into(), token:"fixture-token".into(), mode:"webhook".into(), skip_verify:false, public_base_url:Some("http://localhost".into()) };
    assert!(matches!(create_bot(State(state.clone()), auth(), Json(request)).await, Err(AppError::BadRequest(_))));
    assert_eq!(state.storage.list_bots(None).await.unwrap().len(), 1);
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method == "setWebhook"));
    request = CreateBotReq { name:"Other".into(), token:"fixture-token".into(), mode:"webhook".into(), skip_verify:false, public_base_url:None };
    let Json(result) = create_bot(State(state.clone()), auth(), Json(request)).await.unwrap();
    assert_eq!(result["webhook_setup"], "registered");
    let id = result["bot"]["id"].as_str().unwrap();
    assert_eq!(result["bot"]["webhook_url"], format!("https://example.invalid/api/webhook/{id}"));
    let calls = http.calls.lock().unwrap();
    let payload = &calls.iter().find(|(method,_)| method == "setWebhook").unwrap().1;
    assert!(payload["drop_pending_updates"].is_null() || payload["drop_pending_updates"] == false);
    assert!(payload["allowed_updates"].as_array().unwrap().iter().any(|item| item == "my_chat_member"));
    drop(calls); drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn webhook_creation_without_public_url_or_in_offline_mode_never_calls_telegram_registration() {
    let (mut state, http, path) = fixture().await;
    state.public_url.clear();
    let request = CreateBotReq { name:"Other".into(), token:"fixture-token".into(), mode:"webhook".into(), skip_verify:false, public_base_url:None };
    let Json(result) = create_bot(State(state.clone()), auth(), Json(request)).await.unwrap();
    assert_eq!(result["webhook_setup"], "missing_url");
    let request = CreateBotReq { name:"Offline".into(), token:"offline".into(), mode:"webhook".into(), skip_verify:true, public_base_url:Some("https://example.invalid".into()) };
    let Json(result) = create_bot(State(state.clone()), auth(), Json(request)).await.unwrap();
    assert_eq!(result["webhook_setup"], "skipped");
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method == "setWebhook"));
    drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn adding_a_polling_bot_disables_an_existing_webhook_or_fails() {
    let (state, http, path) = fixture().await;
    let req = || CreateBotReq { name:"Other".into(), token:"fixture-token".into(), mode:"polling".into(), skip_verify:false, public_base_url:None };
    assert!(create_bot(State(state.clone()), auth(), Json(req())).await.is_err());
    assert_eq!(state.storage.list_bots(None).await.unwrap().len(), 1);
    *http.succeed.lock().unwrap() = true;
    let _ = create_bot(State(state.clone()), auth(), Json(req())).await.unwrap();
    let calls = http.calls.lock().unwrap();
    assert!(calls.iter().any(|(method, body)| method == "deleteWebhook" && body["drop_pending_updates"] == false));
    drop(calls); drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn duplicate_bot_is_rejected_before_touching_telegram_webhook() {
    let (state, http, path) = fixture().await;
    *http.succeed.lock().unwrap() = true;
    let request = CreateBotReq { name:"Duplicate".into(), token:"same-token".into(), mode:"polling".into(), skip_verify:false, public_base_url:None };
    assert!(matches!(create_bot(State(state.clone()), auth(), Json(request)).await, Err(AppError::Conflict(_))));
    assert_eq!(state.storage.list_bots(None).await.unwrap().len(), 1);
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method == "deleteWebhook"));
    drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn polling_requests_membership_updates_and_get_chat_accepts_full_info() {
    let (state, http, path) = fixture().await;
    let bot = state.storage.get_bot("bot").await.unwrap().unwrap();
    let tg = state.tg_client(&bot).unwrap();
    assert!(tg.get_updates(10, 5).await.unwrap().is_empty());
    assert_eq!(tg.get_chat(-1000000000001).await.unwrap().title.as_deref(), Some("Test"));
    let calls = http.calls.lock().unwrap();
    let payload = &calls.iter().find(|(method,_)| method == "getUpdates").unwrap().1;
    for wanted in ["message", "chat_member", "my_chat_member", "chat_join_request"] {
        assert!(payload["allowed_updates"].as_array().unwrap().iter().any(|item| item == wanted));
    }
    assert_eq!(payload["offset"], 10);
    drop(calls); drop(tg); drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn successful_telegram_switch_followed_by_db_failure_requires_reconciliation() {
    let (state, http, path) = fixture().await;
    let url = format!("sqlite://{}", path.display());
    let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect(&url).await.unwrap();
    sqlx::query("CREATE TRIGGER fail_bot_update BEFORE UPDATE ON bots BEGIN SELECT RAISE(ABORT, 'fixture'); END")
        .execute(&db).await.unwrap();
    *http.succeed.lock().unwrap() = true;
    let error = update_bot(State(state.clone()), auth(), Path("bot".into()), Json(update(Some("polling")))).await.unwrap_err();
    assert!(error.to_string().contains("Reconcile"));
    assert_eq!(state.storage.get_bot("bot").await.unwrap().unwrap().mode, "webhook");
    assert!(http.calls.lock().unwrap().iter().any(|(method,_)| method == "deleteWebhook"));
    db.close().await; drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn transport_errors_do_not_disclose_bot_token() {
    let http = ReqwestHttpClient::new();
    let error = http.post_json("http://127.0.0.1:0/bot987654:secret-fixture/getMe", &json!({})).await.unwrap_err();
    assert!(!error.to_string().contains("secret-fixture"));
}
