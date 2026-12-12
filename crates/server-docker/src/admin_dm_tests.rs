//! Private admin flows with real SQLite and a fake Telegram API.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tagebot_core::engine::admin_dm::{handle_admin_callback, show_admin_groups};
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::models::{BotRecord, GroupRecord, GroupSettings};
use tagebot_core::state::AppState;
use tagebot_core::telegram::{CallbackQuery, TelegramClient, User};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram {
    roles: Mutex<HashMap<i64, (i64, String, bool)>>,
    calls: Mutex<Vec<(String, Value)>>,
}

#[async_trait]
impl tagebot_core::traits::HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let method = url.rsplit('/').next().unwrap_or("").to_string();
        self.calls
            .lock()
            .unwrap()
            .push((method.clone(), body.clone()));
        match method.as_str() {
            "getChatMember" => {
                let chat_id = body["chat_id"].as_i64().unwrap();
                let user_id = body["user_id"].as_i64().unwrap();
                let (returned_user, status, can_change) = self
                    .roles
                    .lock()
                    .unwrap()
                    .get(&chat_id)
                    .cloned()
                    .unwrap_or((user_id, "member".into(), false));
                Ok(
                    json!({"ok":true,"result":{"status":status,"user":{"id":returned_user,"first_name":"Test"},"can_change_info":can_change}}),
                )
            }
            "sendMessage" => Ok(
                json!({"ok":true,"result":{"message_id":1,"date":1,"chat":{"id":body["chat_id"],"type":"private"}}}),
            ),
            "answerCallbackQuery" | "editMessageText" => Ok(json!({"ok":true,"result":true})),
            _ => Err(AppError::Telegram("unexpected mock request".into())),
        }
    }
    async fn get_json(&self, _url: &str) -> AppResult<Value> {
        Err(AppError::Telegram("unexpected mock GET".into()))
    }
}

fn user() -> User {
    serde_json::from_value(json!({"id":42,"first_name":"Admin"})).unwrap()
}

fn bot(id: &str) -> BotRecord {
    BotRecord {
        id: id.into(),
        owner_user_id: "owner".into(),
        name: "bot".into(),
        username: "bot".into(),
        tg_bot_id: 1,
        token_encrypted: String::new(),
        webhook_secret: String::new(),
        webhook_url: String::new(),
        mode: "webhook".into(),
        is_active: true,
        last_error: None,
        created_at: 1,
        updated_at: 1,
    }
}

fn callback(data: &str, chat_id: i64, chat_type: &str) -> CallbackQuery {
    serde_json::from_value(
        json!({"id":"cb","from":{"id":42,"first_name":"Admin"},"data":data,
        "message":{"message_id":5,"date":1,"chat":{"id":chat_id,"type":chat_type}}}),
    )
    .unwrap()
}

async fn fixture() -> (AppState, Arc<FakeTelegram>, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("tagebot-admin-dm-{}.sqlite", Uuid::new_v4()));
    let storage = Arc::new(
        SqliteStorage::connect(&format!("sqlite://{}", path.display()))
            .await
            .unwrap(),
    );
    let http = Arc::new(FakeTelegram::default());
    let state = AppState {
        storage,
        http: http.clone(),
        app_secret: "test-only-secret".into(),
        public_url: String::new(),
    };
    (state, http, path)
}

async fn add_group(state: &AppState, id: &str, bot_id: &str, chat_id: i64) {
    state
        .storage
        .upsert_group(&GroupRecord {
            id: id.into(),
            bot_id: bot_id.into(),
            tg_chat_id: chat_id,
            title: format!("Group {id}"),
            chat_type: "supergroup".into(),
            is_forum: false,
            is_active: true,
            settings: GroupSettings::default(),
            created_at: 1,
            updated_at: 1,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn pages_bound_membership_checks_and_hide_other_groups() {
    let (state, http, path) = fixture().await;
    for n in 0..9 {
        add_group(&state, &format!("g{n:02}"), "bot-a", -1000 - n).await;
    }
    add_group(&state, "foreign", "bot-b", -5000).await;
    http.roles
        .lock()
        .unwrap()
        .insert(-1000, (42, "administrator".into(), true));
    http.roles
        .lock()
        .unwrap()
        .insert(-1008, (42, "creator".into(), false));
    let tg = TelegramClient::new(http.clone(), "test".into());
    show_admin_groups(&state, &bot("bot-a"), &tg, &user())
        .await
        .unwrap();
    {
        let calls = http.calls.lock().unwrap();
        assert_eq!(
            calls.iter().filter(|(m, _)| m == "getChatMember").count(),
            8
        );
        let sent = calls
            .iter()
            .find(|(m, _)| m == "sendMessage")
            .unwrap()
            .1
            .to_string();
        assert!(sent.contains("Group g00"));
        assert!(
            !sent.contains("Group g01") && !sent.contains("Group g08") && !sent.contains("foreign")
        );
        assert!(sent.contains("adm:p:1"));
    }
    handle_admin_callback(
        &state,
        &bot("bot-a"),
        &tg,
        &callback("adm:p:1", 42, "private"),
    )
    .await
    .unwrap();
    {
        let calls = http.calls.lock().unwrap();
        assert_eq!(
            calls.iter().filter(|(m, _)| m == "getChatMember").count(),
            9
        );
        assert!(calls
            .iter()
            .any(|(m, b)| m == "editMessageText" && b.to_string().contains("Group g08")));
    }
    drop(state);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn callbacks_require_private_origin_same_bot_and_current_authority() {
    let (state, http, path) = fixture().await;
    add_group(&state, "own", "bot-a", -100).await;
    add_group(&state, "foreign", "bot-b", -200).await;
    let tg = TelegramClient::new(http.clone(), "test".into());
    http.roles
        .lock()
        .unwrap()
        .insert(-100, (42, "administrator".into(), true));
    http.roles
        .lock()
        .unwrap()
        .insert(-200, (42, "creator".into(), true));
    handle_admin_callback(
        &state,
        &bot("bot-a"),
        &tg,
        &callback("adm:s:v:0:foreign", 42, "private"),
    )
    .await
    .unwrap();
    handle_admin_callback(
        &state,
        &bot("bot-a"),
        &tg,
        &callback("adm:s:v:0:own", -100, "supergroup"),
    )
    .await
    .unwrap();
    assert!(
        state
            .storage
            .get_group("foreign")
            .await
            .unwrap()
            .unwrap()
            .settings
            .verify_enabled
    );
    assert!(
        state
            .storage
            .get_group("own")
            .await
            .unwrap()
            .unwrap()
            .settings
            .verify_enabled
    );
    assert_eq!(
        http.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == "getChatMember")
            .count(),
        0
    );

    // A stale button, missing permission and a mismatched returned user ID must all fail closed.
    for role in [
        (42, "member", false),
        (42, "administrator", false),
        (99, "creator", true),
    ] {
        http.roles
            .lock()
            .unwrap()
            .insert(-100, (role.0, role.1.into(), role.2));
        handle_admin_callback(
            &state,
            &bot("bot-a"),
            &tg,
            &callback("adm:s:v:0:own", 42, "private"),
        )
        .await
        .unwrap();
        assert!(
            state
                .storage
                .get_group("own")
                .await
                .unwrap()
                .unwrap()
                .settings
                .verify_enabled
        );
    }

    http.roles
        .lock()
        .unwrap()
        .insert(-100, (42, "administrator".into(), true));
    handle_admin_callback(
        &state,
        &bot("bot-a"),
        &tg,
        &callback("adm:s:v:0:own", 42, "private"),
    )
    .await
    .unwrap();
    let group = state.storage.get_group("own").await.unwrap().unwrap();
    assert!(!group.settings.verify_enabled);
    assert_eq!(
        group.settings.block_links,
        GroupSettings::default().block_links
    );
    let logs = state.storage.list_audit_logs(10).await.unwrap();
    assert_eq!(
        logs.iter()
            .filter(|l| l.action == "group.settings.telegram")
            .count(),
        1
    );
    assert!(logs
        .iter()
        .any(|l| l.detail.contains("42") && l.target_id == "own"));
    drop(state);
    let _ = std::fs::remove_file(path);
}
