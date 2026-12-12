//! End-to-end marketplace test using the real SQLite storage and a fake Telegram API.

use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tagebot_core::crypto::encrypt_aes_gcm;
use tagebot_core::engine::process_update;
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::models::BotRecord;
use tagebot_core::state::AppState;
use tagebot_core::telegram::Update;
use tagebot_core::traits::HttpClient;
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram {
    fail_first_message: AtomicBool,
    calls: Mutex<Vec<(String, Value)>>,
}

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let method = url.rsplit('/').next().unwrap_or("").to_string();
        self.calls
            .lock()
            .unwrap()
            .push((method.clone(), body.clone()));
        match method.as_str() {
            "sendMessage" if self.fail_first_message.swap(false, Ordering::SeqCst) => Err(
                AppError::Telegram("simulated private delivery failure".into()),
            ),
            "sendMessage" => Ok(json!({
                "ok": true,
                "result": {"message_id": 1, "date": 1, "chat": {"id": body["chat_id"], "type": "private"}}
            })),
            "answerCallbackQuery" => Ok(json!({"ok": true, "result": true})),
            _ => Err(AppError::Telegram("unexpected fake Telegram method".into())),
        }
    }

    async fn get_json(&self, _url: &str) -> AppResult<Value> {
        Err(AppError::Telegram("unexpected fake Telegram GET".into()))
    }
}

fn callback(update_id: i64) -> Update {
    serde_json::from_value(json!({
        "update_id": update_id,
        "callback_query": {
            "id": "same-callback", "from": {"id": 42, "first_name": "Alice"},
            "data": "mall:redeem:item"
        }
    }))
    .unwrap()
}

fn myredemptions(update_id: i64, user_id: i64) -> Update {
    serde_json::from_value(json!({
        "update_id": update_id,
        "message": {
            "message_id": update_id, "date": 1,
            "from": {"id": user_id, "first_name": "Test"},
            "chat": {"id": user_id, "type": "private"}, "text": "/myredemptions"
        }
    }))
    .unwrap()
}

async fn cleanup(path: PathBuf) {
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn failed_delivery_remains_recoverable_and_callback_replay_is_idempotent() {
    let path = std::env::temp_dir().join(format!("tagebot-mall-engine-{}.sqlite", Uuid::new_v4()));
    let storage = Arc::new(
        SqliteStorage::connect(&format!("sqlite://{}", path.display()))
            .await
            .unwrap(),
    );
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path))
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES('group','bot-1',-100,1,1); \
         INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES('member','group',42,100,1,1); \
         INSERT INTO mall_items(id,group_id,title,cost_points,stock,created_at,updated_at) VALUES('item','group','Test item',10,1,1,1); \
         INSERT INTO mall_cdkeys(id,item_id,group_id,code,status,created_at) VALUES('card','item','group','TEST-CARD-SECRET','available',1);"
    ).execute(&db).await.unwrap();

    let http = Arc::new(FakeTelegram {
        fail_first_message: AtomicBool::new(true),
        ..FakeTelegram::default()
    });
    let secret = "test-only-application-key";
    let state = AppState {
        storage: storage.clone(),
        http: http.clone(),
        app_secret: secret.into(),
        public_url: String::new(),
    };
    let bot = BotRecord {
        id: "bot-1".into(),
        owner_user_id: "owner".into(),
        name: "test".into(),
        username: String::new(),
        tg_bot_id: 1,
        token_encrypted: encrypt_aes_gcm(secret, "fake-test-token").unwrap(),
        webhook_secret: "test".into(),
        webhook_url: String::new(),
        mode: "webhook".into(),
        is_active: true,
        last_error: None,
        created_at: 1,
        updated_at: 1,
    };

    // The database commits before this fake Telegram client fails the first private message.
    process_update(&state, &bot, callback(1)).await.unwrap();
    process_update(&state, &bot, callback(2)).await.unwrap();
    let points: i64 = sqlx::query_scalar("SELECT points FROM group_members WHERE id='member'")
        .fetch_one(&db)
        .await
        .unwrap();
    let ledger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger WHERE source='mall_redeem'")
            .fetch_one(&db)
            .await
            .unwrap();
    let order_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mall_redemptions")
        .fetch_one(&db)
        .await
        .unwrap();
    let pending_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='pending'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let claimed_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mall_cdkeys WHERE status='claimed' AND claimed_by_tg_id=42",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        (
            points,
            ledger_count,
            order_count,
            pending_count,
            claimed_count
        ),
        (90, 1, 1, 1, 1)
    );
    {
        let calls = http.calls.lock().unwrap();
        assert_eq!(
            calls
                .iter()
                .filter(|(method, _)| method == "sendMessage")
                .count(),
            1,
            "replay must not automatically redeliver"
        );
        let callbacks: Vec<_> = calls
            .iter()
            .filter(|(method, _)| method == "answerCallbackQuery")
            .collect();
        assert_eq!(callbacks.len(), 2);
        assert!(
            callbacks
                .iter()
                .all(|(_, body)| !body.to_string().contains("TEST-CARD-SECRET")),
            "callback must not expose the code"
        );
    }

    // Only Alice receives her card when she explicitly queries in private.
    process_update(&state, &bot, myredemptions(3, 42))
        .await
        .unwrap();
    let delivered_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='sent'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        delivered_count, 1,
        "successful retrieval must confirm delivery"
    );
    process_update(&state, &bot, myredemptions(4, 43))
        .await
        .unwrap();
    {
        let calls = http.calls.lock().unwrap();
        let messages: Vec<_> = calls
            .iter()
            .filter(|(method, _)| method == "sendMessage")
            .map(|(_, body)| body)
            .collect();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1]["chat_id"], json!(42));
        assert!(messages[1]["text"]
            .as_str()
            .unwrap()
            .contains("TEST-CARD-SECRET"));
        assert_eq!(messages[2]["chat_id"], json!(43));
        assert!(!messages[2]["text"]
            .as_str()
            .unwrap()
            .contains("TEST-CARD-SECRET"));
    }
    drop(state);
    drop(storage);
    db.close().await;
    cleanup(path).await;
}
