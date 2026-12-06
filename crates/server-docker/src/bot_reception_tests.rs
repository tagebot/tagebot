//! Bot reception transitions against SQLite and a fake Telegram API.
use crate::http_reqwest::ReqwestHttpClient;
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use teleops_core::api::bots::{create_bot, set_webhook, sync_commands, update_bot, CreateBotReq, SetWebhookReq, UpdateBotReq};
use teleops_core::api::middleware::AuthUser;
use teleops_core::crypto::{encrypt_aes_gcm, JwtClaims};
use teleops_core::error::{AppError, AppResult};
use teleops_core::models::BotRecord;
use teleops_core::state::AppState;
use teleops_core::traits::HttpClient;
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
            "getChat" => Ok(json!({"ok":true,"result":{"id":-1000000000001_i64,"type":"supergroup","title":"Test","accent_color_id":0}})),
            _ => Ok(json!({"ok":true,"result":*self.succeed.lock().unwrap()})),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected request".into())) }
}

fn auth() -> AuthUser { AuthUser(JwtClaims { sub:"owner".into(), username:"owner".into(), role:"super_admin".into(), exp:9999999999, iat:1, account_version:Some(1) }) }
fn update(mode: Option<&str>) -> UpdateBotReq { UpdateBotReq { name:None, token:None, mode:mode.map(str::to_owned), is_active:None } }

async fn fixture() -> (AppState, Arc<FakeTelegram>, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("teleops-reception-{}.sqlite", Uuid::new_v4()));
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
    let payload = &calls.iter().find(|(method,_)| method == "setWebhook").unwrap().1;
    for wanted in ["message", "callback_query", "chat_member", "my_chat_member", "chat_join_request"] {
        assert!(payload["allowed_updates"].as_array().unwrap().iter().any(|item| item == wanted));
    }
    drop(calls); drop(state); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn adding_a_polling_bot_disables_an_existing_webhook_or_fails() {
    let (state, http, path) = fixture().await;
    let req = || CreateBotReq { name:"Other".into(), token:"fixture-token".into(), mode:"polling".into(), skip_verify:false };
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
    let request = CreateBotReq { name:"Duplicate".into(), token:"same-token".into(), mode:"polling".into(), skip_verify:false };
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
