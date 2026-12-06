//! Integration checks use a disposable SQLite database and a fake Telegram API.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::sync::Arc;
use teleops_core::crypto::encrypt_aes_gcm;
use teleops_core::engine::admin_group::handle_admin_points;
use teleops_core::engine::process_update;
use teleops_core::error::{AppError, AppResult};
use teleops_core::models::{BotRecord, GroupRecord, GroupSettings};
use teleops_core::state::AppState;
use teleops_core::telegram::Update;
use teleops_core::telegram::{Message, TelegramClient, User};
use teleops_core::traits::HttpClient;
use uuid::Uuid;

struct FakeTelegram;

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        match url.rsplit('/').next().unwrap_or("") {
            "getChatMember" => {
                let id = body["user_id"].as_i64().unwrap();
                if id == 9 {
                    return Err(AppError::Telegram("unavailable".into()));
                }
                let status = match id {
                    1 => "administrator",
                    4 => "left",
                    5 | 6 => "restricted",
                    _ => "member",
                };
                Ok(
                    json!({"ok": true, "result": {"status":status, "is_member":id == 5,
                    "user":{"id":id,"first_name":"test","is_bot":id == 3}}}),
                )
            }
            "sendMessage" => Ok(json!({"ok":true,"result":{
                "message_id":123,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}
            }})),
            _ => Err(AppError::Telegram("unexpected test method".into())),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> {
        Err(AppError::Telegram("unexpected test request".into()))
    }
}

fn user(id: i64) -> User {
    serde_json::from_value(json!({"id":id,"first_name":"test","is_bot":false})).unwrap()
}

fn message(id: i64, sender_id: i64, target_id: Option<i64>) -> Message {
    serde_json::from_value(json!({
        "message_id":id,"date":1,"from":{"id":sender_id,"first_name":"test"},
        "chat":{"id":-100,"type":"supergroup"},
        "reply_to_message":target_id.map(|target| json!({
            "message_id":55,"date":1,"chat":{"id":-100,"type":"supergroup"},
            "from":{"id":target,"first_name":"member"}
        }))
    }))
    .unwrap()
}

#[tokio::test]
async fn group_points_require_real_membership_and_replayed_message_cannot_double_apply() {
    let path = std::env::temp_dir().join(format!("teleops-admin-group-{}.sqlite", Uuid::new_v4()));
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
    sqlx::query("INSERT INTO groups (id, bot_id, tg_chat_id, created_at, updated_at) VALUES ('group', 'bot', -100, 1, 1)")
        .execute(&db).await.unwrap();
    let http = Arc::new(FakeTelegram);
    let state = AppState {
        storage: storage.clone(),
        http: http.clone(),
        app_secret: "test-only-key".into(),
        public_url: String::new(),
    };
    let tg = TelegramClient::new(http, "test-only-token".into());
    let bot = BotRecord {
        id: "bot".into(),
        owner_user_id: "owner".into(),
        name: "test".into(),
        username: "MyBot".into(),
        tg_bot_id: 1,
        token_encrypted: String::new(),
        webhook_secret: String::new(),
        webhook_url: String::new(),
        mode: "webhook".into(),
        is_active: true,
        last_error: None,
        created_at: 1,
        updated_at: 1,
    };
    let group = GroupRecord {
        id: "group".into(),
        bot_id: bot.id.clone(),
        tg_chat_id: -100,
        title: "test".into(),
        chat_type: "supergroup".into(),
        is_forum: false,
        is_active: true,
        settings: GroupSettings::default(),
        created_at: 1,
        updated_at: 1,
    };

    let request = message(100, 1, Some(2));
    assert!(handle_admin_points(
        &state,
        &bot,
        &group,
        &tg,
        &request,
        &user(1),
        "/addpoints",
        "50 reward"
    )
    .await
    .unwrap());
    assert!(handle_admin_points(
        &state,
        &bot,
        &group,
        &tg,
        &request,
        &user(1),
        "/addpoints",
        "50 reward"
    )
    .await
    .unwrap());
    let balance: i64 = sqlx::query_scalar(
        "SELECT points FROM group_members WHERE group_id='group' AND tg_user_id=2",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let entries: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM points_ledger WHERE group_id='group' AND tg_user_id=2",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let remark: String = sqlx::query_scalar(
        "SELECT remark FROM points_ledger WHERE group_id='group' AND tg_user_id=2",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!((balance, entries), (50, 1));
    assert!(remark.contains("管理员 1"));

    // A non-administrator, a bot, a departed user and an unverifiable user
    // cannot cause balance or ledger changes, even when addressed by ID.
    for (sender, target) in [(2, 2), (1, 3), (1, 4), (1, 6), (1, 9)] {
        let req = message(200 + target, sender, None);
        let args = format!("{target} 10");
        assert!(handle_admin_points(
            &state,
            &bot,
            &group,
            &tg,
            &req,
            &user(sender),
            "/addpoints",
            &args
        )
        .await
        .unwrap());
    }
    let insufficient = message(300, 1, Some(2));
    assert!(handle_admin_points(
        &state,
        &bot,
        &group,
        &tg,
        &insufficient,
        &user(1),
        "/removepoints",
        "60"
    )
    .await
    .unwrap());
    let balance: i64 = sqlx::query_scalar(
        "SELECT points FROM group_members WHERE group_id='group' AND tg_user_id=2",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let entries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!((balance, entries), (50, 1));

    // A restricted user still in the group can receive points.
    let restricted = message(301, 1, None);
    assert!(handle_admin_points(
        &state,
        &bot,
        &group,
        &tg,
        &restricted,
        &user(1),
        "/addpoints",
        "5 7"
    )
    .await
    .unwrap());
    let points: i64 = sqlx::query_scalar(
        "SELECT points FROM group_members WHERE group_id='group' AND tg_user_id=5",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(points, 7);
    db.close().await;
    drop(state);
    drop(storage);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn dispatch_only_executes_commands_addressed_to_this_bot_and_preserves_admin_reports() {
    let path =
        std::env::temp_dir().join(format!("teleops-admin-dispatch-{}.sqlite", Uuid::new_v4()));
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
    sqlx::query("INSERT INTO groups (id, bot_id, tg_chat_id, title, created_at, updated_at) VALUES ('group', 'bot', -100, 'test', 1, 1)")
        .execute(&db).await.unwrap();
    let http = Arc::new(FakeTelegram);
    let secret = "test-only-application-key";
    let state = AppState {
        storage: storage.clone(),
        http,
        app_secret: secret.into(),
        public_url: String::new(),
    };
    let bot = BotRecord {
        id: "bot".into(),
        owner_user_id: "owner".into(),
        name: "test".into(),
        username: "MyBot".into(),
        tg_bot_id: 1,
        token_encrypted: encrypt_aes_gcm(secret, "fake-token").unwrap(),
        webhook_secret: "secret".into(),
        webhook_url: String::new(),
        mode: "webhook".into(),
        is_active: true,
        last_error: None,
        created_at: 1,
        updated_at: 1,
    };
    let make_update = |update_id: i64, msg_id: i64, sender_id: i64, text: &str| -> Update {
        serde_json::from_value(json!({"update_id":update_id,"message":{
            "message_id":msg_id,"date":1,"text":text,"from":{"id":sender_id,"first_name":"test"},
            "chat":{"id":-100,"type":"supergroup","title":"test"},
            "reply_to_message":{"message_id":55,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"member"}}
        }})).unwrap()
    };

    process_update(
        &state,
        &bot,
        make_update(1, 100, 1, "/addpoints@OtherBot 30"),
    )
    .await
    .unwrap();
    let entries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(entries, 0);
    process_update(&state, &bot, make_update(2, 101, 1, "@MyBot addpoints 30"))
        .await
        .unwrap();
    process_update(&state, &bot, make_update(3, 101, 1, "@MyBot addpoints 30"))
        .await
        .unwrap();
    let points: i64 = sqlx::query_scalar(
        "SELECT points FROM group_members WHERE group_id='group' AND tg_user_id=2",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let entries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!((points, entries), (30, 1));
    process_update(&state, &bot, make_update(5, 103, 1, "@MyBot 增加积分 10"))
        .await
        .unwrap();
    let points: i64 = sqlx::query_scalar(
        "SELECT points FROM group_members WHERE group_id='group' AND tg_user_id=2",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(points, 40);
    process_update(&state, &bot, make_update(4, 102, 2, "@admin spam"))
        .await
        .unwrap();
    let reports: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM report_logs WHERE group_id='group' AND reporter_user_id=2",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(reports, 1);
    db.close().await;
    drop(state);
    drop(storage);
    let _ = std::fs::remove_file(path);
}
