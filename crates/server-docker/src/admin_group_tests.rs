//! Integration checks use a disposable SQLite database and a fake Telegram API.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::sync::Arc;
use tagebot_core::crypto::encrypt_aes_gcm;
use tagebot_core::engine::admin_group::handle_admin_points;
use tagebot_core::engine::process_update;
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::models::{BotRecord, GroupRecord, GroupSettings};
use tagebot_core::state::AppState;
use tagebot_core::telegram::Update;
use tagebot_core::telegram::{Message, TelegramClient, User};
use tagebot_core::traits::{HttpClient, StorageRepo};
use uuid::Uuid;

struct FakeTelegram;

#[tokio::test]
async fn webhook_retries_failed_group_lifecycle_before_acknowledging() {
    use axum::{extract::{Path, State}, http::{HeaderMap, StatusCode}, response::IntoResponse, Json};
    use tagebot_core::api::webhook::telegram_webhook;

    let path = std::env::temp_dir().join(format!("tagebot-webhook-retry-{}.sqlite", Uuid::new_v4()));
    let url = format!("sqlite://{}", path.display());
    let storage = Arc::new(SqliteStorage::connect(&url).await.unwrap());
    let db = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
    let secret = "test-only-application-key";
    let bot = BotRecord { id: "bot".into(), owner_user_id: "owner".into(), name: "test".into(),
        username: "MyBot".into(), tg_bot_id: 1234,
        token_encrypted: encrypt_aes_gcm(secret, "fake-token").unwrap(),
        webhook_secret: "test-secret".into(), webhook_url: String::new(), mode: "webhook".into(),
        is_active: true, last_error: None, created_at: 1, updated_at: 1 };
    storage.create_bot(&bot).await.unwrap();
    let state = AppState { storage: storage.clone(), http: Arc::new(FakeTelegram),
        app_secret: secret.into(), public_url: String::new() };
    let mut headers = HeaderMap::new();
    headers.insert("x-telegram-bot-api-secret-token", "test-secret".parse().unwrap());
    let event: Update = serde_json::from_value(json!({"update_id":1,"my_chat_member":{
        "chat":{"id":-100,"type":"group","title":"Fixture"},
        "from":{"id":9,"is_bot":false,"first_name":"Admin"},"date":1,
        "old_chat_member":{"status":"left","user":{"id":1234,"is_bot":true,"first_name":"bot"}},
        "new_chat_member":{"status":"member","user":{"id":1234,"is_bot":true,"first_name":"bot"}}
    }})).unwrap();
    assert!(event.is_group_lifecycle());

    sqlx::query("CREATE TRIGGER fail_group_insert BEFORE INSERT ON groups BEGIN SELECT RAISE(FAIL,'injected storage failure'); END")
        .execute(&db).await.unwrap();
    let failure = telegram_webhook(State(state.clone()), Path(bot.id.clone()), headers.clone(), Json(event.clone()))
        .await.err().expect("group storage failure must be retried");
    assert_eq!(failure.into_response().status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(storage.get_group_by_chat(&bot.id, -100).await.unwrap().is_none());

    sqlx::query("DROP TRIGGER fail_group_insert").execute(&db).await.unwrap();
    let response = telegram_webhook(State(state.clone()), Path(bot.id.clone()), headers, Json(event)).await.unwrap();
    assert_eq!(response.into_response().status(), StatusCode::OK);
    assert!(storage.get_group_by_chat(&bot.id, -100).await.unwrap().unwrap().is_active);
    db.close().await;
    drop(state); drop(storage); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn bot_membership_updates_create_suspend_and_restore_group_without_losing_settings() {
    let path = std::env::temp_dir().join(format!("tagebot-group-lifecycle-{}.sqlite", Uuid::new_v4()));
    let storage = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let secret = "test-only-application-key";
    let state = AppState { storage: storage.clone(), http: Arc::new(FakeTelegram), app_secret: secret.into(), public_url: String::new() };
    let bot = BotRecord { id: "bot".into(), owner_user_id: "owner".into(), name: "test".into(), username: "MyBot".into(),
        tg_bot_id: 1234, token_encrypted: encrypt_aes_gcm(secret, "fake-token").unwrap(),
        webhook_secret: "secret".into(), webhook_url: String::new(), mode: "webhook".into(), is_active: true,
        last_error: None, created_at: 1, updated_at: 1 };
    let event = |update_id, chat_id, chat_type: &str, title: &str, status: &str, bot_id, is_member: Option<bool>| -> Update {
        let mut new_member = json!({"status":status,"user":{"id":bot_id,"is_bot":true,"first_name":"bot"}});
        if let Some(value) = is_member { new_member["is_member"] = json!(value); }
        serde_json::from_value(json!({"update_id":update_id,"my_chat_member":{
            "chat":{"id":chat_id,"type":chat_type,"title":title,"is_forum":true},
            "from":{"id":2,"first_name":"admin"},"date":1,
            "old_chat_member":{"status":"left","user":{"id":bot_id,"is_bot":true,"first_name":"bot"}},
            "new_chat_member":new_member
        }})).unwrap()
    };
    process_update(&state, &bot, event(1, -100, "supergroup", "Original", "member", 1234, None)).await.unwrap();
    let group = storage.get_group_by_chat(&bot.id, -100).await.unwrap().unwrap();
    assert_eq!(group.title, "Original");
    assert!(group.is_active && group.is_forum);
    assert!(storage.set_group_bool_setting(&bot.id, &group.id, "block_links", true).await.unwrap());

    process_update(&state, &bot, event(2, -100, "supergroup", "Original", "left", 1234, None)).await.unwrap();
    assert!(!storage.get_group_by_chat(&bot.id, -100).await.unwrap().unwrap().is_active);
    process_update(&state, &bot, event(3, -100, "supergroup", "Original", "member", 9999, None)).await.unwrap();
    assert!(!storage.get_group_by_chat(&bot.id, -100).await.unwrap().unwrap().is_active);
    process_update(&state, &bot, event(4, -100, "supergroup", "Renamed", "restricted", 1234, Some(true))).await.unwrap();
    let restored = storage.get_group_by_chat(&bot.id, -100).await.unwrap().unwrap();
    assert_eq!((restored.id, restored.title, restored.is_active, restored.settings.block_links),
        (group.id, "Renamed".into(), true, true));
    process_update(&state, &bot, event(5, -100, "supergroup", "Renamed", "restricted", 1234, Some(false))).await.unwrap();
    assert!(!storage.get_group_by_chat(&bot.id, -100).await.unwrap().unwrap().is_active);
    process_update(&state, &bot, event(6, -200, "group", "Unknown", "kicked", 1234, None)).await.unwrap();
    process_update(&state, &bot, event(7, 200, "private", "Private", "member", 1234, None)).await.unwrap();
    assert!(storage.get_group_by_chat(&bot.id, -200).await.unwrap().is_none());
    assert!(storage.get_group_by_chat(&bot.id, 200).await.unwrap().is_none());

    // Telegram may deliver the new-side and old-side migration messages in
    // either order; both must preserve the internal UUID and other bot scopes.
    let before = storage.get_group_by_chat(&bot.id, -100).await.unwrap().unwrap();
    let mut other = before.clone(); other.id = "other-group".into(); other.bot_id = "other-bot".into();
    storage.upsert_group(&other).await.unwrap();
    let migrated: Update = serde_json::from_value(json!({"update_id":8,"message":{
        "message_id":8,"date":1,"chat":{"id":-100123,"type":"supergroup","title":"New Title","is_forum":true},"migrate_from_chat_id":-100
    }})).unwrap();
    process_update(&state, &bot, migrated.clone()).await.unwrap();
    process_update(&state, &bot, migrated).await.unwrap();
    let old_side: Update = serde_json::from_value(json!({"update_id":9,"message":{
        "message_id":9,"date":1,"chat":{"id":-100,"type":"group","title":"Old Title"},"migrate_to_chat_id":-100123
    }})).unwrap();
    process_update(&state, &bot, old_side).await.unwrap();
    let migrated_group = storage.get_group_by_chat(&bot.id, -100123).await.unwrap().unwrap();
    assert_eq!(migrated_group.id, before.id);
    assert_eq!(migrated_group.title, "New Title");
    assert!(migrated_group.is_forum && migrated_group.settings.block_links);
    assert!(storage.get_group_by_chat(&bot.id, -100).await.unwrap().is_none());
    assert_eq!(storage.get_group_by_chat("other-bot", -100).await.unwrap().unwrap().id, "other-group");
    drop(state); drop(storage); let _ = std::fs::remove_file(path);
}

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
    let path = std::env::temp_dir().join(format!("tagebot-admin-group-{}.sqlite", Uuid::new_v4()));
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
        std::env::temp_dir().join(format!("tagebot-admin-dispatch-{}.sqlite", Uuid::new_v4()));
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
    process_update(&state, &bot, make_update(6, 104, 1, "加积分 50 活动奖励"))
        .await.unwrap();
    let deduct = make_update(7, 105, 1, "扣积分 10 违规扣分");
    process_update(&state, &bot, deduct.clone()).await.unwrap();
    process_update(&state, &bot, deduct).await.unwrap();
    // Plain Chinese aliases have exactly the same live administrator check.
    process_update(&state, &bot, make_update(8, 106, 2, "加分 999"))
        .await.unwrap();
    let member = storage.get_member("group", 2).await.unwrap().unwrap();
    assert_eq!(member.points, 80);
    assert_eq!(storage.list_points_ledger("group", Some(2), 100).await.unwrap().len(), 4);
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
