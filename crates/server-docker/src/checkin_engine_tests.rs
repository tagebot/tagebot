//! End-to-end group check-in with a disposable database and mocked Telegram.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, atomic::{AtomicU8, Ordering}};
use teleops_core::{crypto::encrypt_aes_gcm, engine::process_update,
    error::{AppError, AppResult}, models::{BotRecord, GroupRecord, GroupSettings},
    state::AppState, telegram::Update, traits::{HttpClient, StorageRepo}};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram {
    calls: Mutex<Vec<Value>>,
    failure: AtomicU8,
}

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        if !url.ends_with("/sendMessage") { return Err(AppError::Telegram("unexpected method".into())); }
        self.calls.lock().unwrap().push(body.clone());
        match self.failure.swap(0, Ordering::SeqCst) {
            1 => return Ok(json!({"ok":false,"description":"Bad Request: can't parse entities"})),
            2 => return Err(AppError::Telegram("HTTP POST failed: timeout".into())),
            _ => (),
        }
        Ok(json!({"ok":true,"result":{"message_id":123,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}}))
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected".into())) }
}

fn update(id: i64, user: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,
        "from":{"id":user,"is_bot":false,"first_name":"Test"},
        "chat":{"id":-1001234567890i64,"type":"supergroup","title":"Group"},"text":text}})).unwrap()
}

#[tokio::test]
async fn addressed_and_text_checkins_are_idempotent_and_errors_are_visible() {
    let path = std::env::temp_dir().join(format!("teleops-checkin-engine-{}.db", Uuid::new_v4()));
    let repo = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let http = Arc::new(FakeTelegram::default());
    let secret = "test-secret";
    let state = AppState { storage:repo.clone(), http:http.clone(), app_secret:secret.into(), public_url:String::new() };
    let bot = BotRecord { id:"bot".into(), owner_user_id:"owner".into(), name:"Bot".into(), username:"MyBot".into(),
        tg_bot_id:123, token_encrypted:encrypt_aes_gcm(secret,"test-token").unwrap(), webhook_secret:"test".into(),
        webhook_url:String::new(), mode:"polling".into(), is_active:true, last_error:None, created_at:1, updated_at:1 };
    let settings = GroupSettings { checkin_auto_delete_secs:0, ..GroupSettings::default() };
    let group = GroupRecord { id:"group".into(), bot_id:"bot".into(), tg_chat_id:-1001234567890,
        title:"Group".into(), chat_type:"supergroup".into(), is_forum:false, is_active:true, settings, created_at:1, updated_at:1 };
    repo.upsert_group(&group).await.unwrap();

    // A bot-addressed command is available even with Telegram privacy mode;
    // a plain keyword is tested separately, once Telegram has delivered it.
    process_update(&state, &bot, update(1, 11, "/checkin@MyBot")).await.unwrap();
    process_update(&state, &bot, update(2, 11, "签到")).await.unwrap();
    let m = repo.get_member("group",11).await.unwrap().unwrap();
    assert_eq!(m.total_checkins, 1);
    assert_eq!(repo.list_points_ledger("group",Some(11),100).await.unwrap().len(),1);
    assert_eq!(http.calls.lock().unwrap().len(),2);

    // Commands for another bot must not be processed.
    process_update(&state, &bot, update(3, 12, "/checkin@OtherBot")).await.unwrap();
    assert_eq!(http.calls.lock().unwrap().len(),2);
    assert!(repo.list_points_ledger("group",Some(12),100).await.unwrap().is_empty());

    // Telegram explicitly rejected formatting: send one safe plain fallback,
    // without retrying the already committed point transaction.
    http.failure.store(1, Ordering::SeqCst);
    process_update(&state, &bot, update(4, 13, "/checkin@MyBot")).await.unwrap();
    let calls = http.calls.lock().unwrap().clone();
    assert_eq!(calls.len(),4);
    assert!(calls[3]["text"].as_str().unwrap().contains("签到成功"));
    assert!(calls[3].get("parse_mode").is_none());
    assert_eq!(repo.list_points_ledger("group",Some(13),100).await.unwrap().len(),1);

    // A transport timeout is ambiguous: do not send a duplicate fallback.
    http.failure.store(2, Ordering::SeqCst);
    process_update(&state, &bot, update(5, 14, "/checkin@MyBot")).await.unwrap();
    assert_eq!(http.calls.lock().unwrap().len(),5);
    assert_eq!(repo.list_points_ledger("group",Some(14),100).await.unwrap().len(),1);

    let mut disabled = group.settings.clone(); disabled.checkin_enabled = false;
    repo.update_group_settings("group", &disabled).await.unwrap();
    process_update(&state, &bot, update(6, 15, "/checkin@MyBot")).await.unwrap();
    assert!(http.calls.lock().unwrap().last().unwrap()["text"].as_str().unwrap().contains("尚未开启签到"));
    assert!(repo.list_points_ledger("group",Some(15),100).await.unwrap().is_empty());
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}
