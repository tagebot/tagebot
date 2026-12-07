//! End-to-end group check-in with a disposable database and mocked Telegram.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, atomic::{AtomicU8, AtomicUsize, Ordering}};
use teleops_core::{crypto::encrypt_aes_gcm, engine::process_update,
    error::{AppError, AppResult}, models::{BotRecord, GroupRecord, GroupSettings},
    state::AppState, telegram::Update, traits::{HttpClient, StorageRepo}};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram {
    calls: Mutex<Vec<Value>>,
    failure: AtomicU8,
    other_calls: AtomicUsize,
    callback_calls: Mutex<Vec<(String, Value)>>,
}

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        if let Some(method) = url.rsplit('/').next() {
            if method == "editMessageText" || method == "answerCallbackQuery" {
                self.callback_calls.lock().unwrap().push((method.to_string(), body.clone()));
                return Ok(json!({"ok":true,"result":true}));
            }
        }
        if !url.ends_with("/sendMessage") {
            self.other_calls.fetch_add(1, Ordering::SeqCst);
            return Err(AppError::Telegram("unexpected method".into()));
        }
        self.calls.lock().unwrap().push(body.clone());
        if let Some(rows) = body.pointer("/reply_markup/inline_keyboard").and_then(Value::as_array) {
            if rows.iter().flat_map(|row| row.as_array().into_iter().flatten()).any(|button| {
                button.get("callback_data").and_then(Value::as_str).is_some_and(|data| data.is_empty() || data.len() > 64)
            }) {
                return Ok(json!({"ok":false,"description":"Bad Request: BUTTON_DATA_INVALID"}));
            }
        }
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

fn callback(id: i64, user: i64, chat: i64, data: &str) -> Update {
    serde_json::from_value(json!({"update_id":id,"callback_query":{
        "id":id.to_string(),"from":{"id":user,"is_bot":false,"first_name":"Test"},
        "data":data,"message":{"message_id":123,"date":1,"chat":{"id":chat,"type":"supergroup"}}
    }})).unwrap()
}

#[tokio::test]
async fn calendar_callbacks_fit_telegram_limits_and_enforce_owner_and_group() {
    let path = std::env::temp_dir().join(format!("teleops-calendar-{}.db", Uuid::new_v4()));
    let repo = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let http = Arc::new(FakeTelegram::default());
    let secret = "test-secret";
    let state = AppState { storage:repo.clone(), http:http.clone(), app_secret:secret.into(), public_url:String::new() };
    let bot = BotRecord { id:"bot".into(), owner_user_id:"owner".into(), name:"Bot".into(), username:"MyBot".into(),
        tg_bot_id:123, token_encrypted:encrypt_aes_gcm(secret,"test-token").unwrap(), webhook_secret:"test".into(),
        webhook_url:String::new(), mode:"polling".into(), is_active:true, last_error:None, created_at:1, updated_at:1 };
    let group_id = "12345678-1234-1234-1234-123456789abc";
    let group = GroupRecord { id:group_id.into(), bot_id:bot.id.clone(), tg_chat_id:-1001234567890,
        title:"Group".into(), chat_type:"supergroup".into(), is_forum:false, is_active:true,
        settings:GroupSettings::default(), created_at:1, updated_at:1 };
    repo.upsert_group(&group).await.unwrap();
    let uid = 9_000_000_001i64;
    process_update(&state, &bot, update(301, uid, "签到")).await.unwrap();
    process_update(&state, &bot, update(302, uid, "签到日历")).await.unwrap();
    let calls = http.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2, "calendar must not be rejected for oversized callback data");
    assert!(calls[1]["text"].as_str().unwrap().contains("签到日历"));
    let compact = group_id.replace('-', "");
    let list = format!("cl:{compact}:{uid}");
    assert!(list.len() <= 64);
    if let Some(button) = calls[1].pointer("/reply_markup/inline_keyboard/0/0/callback_data").and_then(Value::as_str) {
        assert_eq!(button, list);
    }

    process_update(&state, &bot, callback(303, uid + 1, group.tg_chat_id, &list)).await.unwrap();
    process_update(&state, &bot, callback(304, uid, group.tg_chat_id - 1, &list)).await.unwrap();
    let mut other_bot = bot.clone(); other_bot.id = "another-bot".into();
    process_update(&state, &other_bot, callback(305, uid, group.tg_chat_id, &list)).await.unwrap();
    let observed = http.callback_calls.lock().unwrap().clone();
    assert_eq!(observed.len(), 3);
    assert!(observed.iter().all(|(method, body)| method == "answerCallbackQuery" && body["show_alert"] == true));

    // A legacy callback with the original hyphenated group ID is still routed.
    process_update(&state, &bot, callback(306, uid, group.tg_chat_id,
        &format!("checkin:makeup_list:{group_id}:{uid}"))).await.unwrap();
    assert!(http.callback_calls.lock().unwrap().len() > 3);
    let date_button = http.callback_calls.lock().unwrap().iter()
        .find(|(method, _)| method == "editMessageText")
        .and_then(|(_, body)| body.pointer("/reply_markup/inline_keyboard/0/0/callback_data"))
        .and_then(Value::as_str).map(str::to_owned);
    if let Some(date_button) = date_button {
        assert!(date_button.len() <= 64);
        assert!(date_button.starts_with(&format!("cd:{compact}:{uid}:")));
        let before = repo.get_member(group_id, uid).await.unwrap().unwrap().points;
        process_update(&state, &bot, callback(307, uid + 1, group.tg_chat_id, &date_button)).await.unwrap();
        process_update(&state, &bot, callback(308, uid, group.tg_chat_id - 1, &date_button)).await.unwrap();
        assert_eq!(repo.get_member(group_id, uid).await.unwrap().unwrap().points, before);
        process_update(&state, &bot, callback(309, uid, group.tg_chat_id, &date_button)).await.unwrap();
        process_update(&state, &bot, callback(310, uid, group.tg_chat_id, &date_button)).await.unwrap();
        assert_eq!(repo.get_member(group_id, uid).await.unwrap().unwrap().points, before + 1);
    }
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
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
    let settings = GroupSettings { checkin_auto_delete_secs:0,
        checkin_success_template:"签到成功".into(), checkin_duplicate_template:"已经签到".into(),
        points_levels: vec![teleops_core::models::PointsLevel {label:"初阶".into(), min_points:0},
            teleops_core::models::PointsLevel {label:"进阶".into(), min_points:10}],
        ..GroupSettings::default() };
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
    for call in http.calls.lock().unwrap().iter() {
        let text = call["text"].as_str().unwrap();
        assert!(text.contains("当前积分：1"));
        assert!(text.contains("等级：初阶"));
        assert!(text.contains("还需 9 积分"));
    }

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
    assert!(calls[3]["text"].as_str().unwrap().contains("等级：初阶"));
    assert!(calls[3].get("parse_mode").is_none());
    assert_eq!(repo.list_points_ledger("group",Some(13),100).await.unwrap().len(),1);

    // A transport timeout is ambiguous: do not send a duplicate fallback.
    http.failure.store(2, Ordering::SeqCst);
    process_update(&state, &bot, update(5, 14, "/checkin@MyBot")).await.unwrap();
    assert_eq!(http.calls.lock().unwrap().len(),5);
    assert_eq!(repo.list_points_ledger("group",Some(14),100).await.unwrap().len(),1);

    // The leaderboard formerly swallowed Telegram errors. A rejected custom
    // template gets one plain message, while uncertain timeouts are not retried.
    http.failure.store(1, Ordering::SeqCst);
    process_update(&state, &bot, update(6, 11, "签到排行")).await.unwrap();
    let calls = http.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 7);
    assert!(calls[6]["text"].as_str().unwrap().contains("排行暂时无法显示"));
    assert!(calls[6].get("parse_mode").is_none());
    http.failure.store(2, Ordering::SeqCst);
    process_update(&state, &bot, update(7, 11, "签到排行")).await.unwrap();
    assert_eq!(http.calls.lock().unwrap().len(), 8);
    // No filter matched: querying Telegram for sender administrator status
    // would unnecessarily block every check-in on another network request.
    assert_eq!(http.other_calls.load(Ordering::SeqCst), 0);

    let mut disabled = group.settings.clone(); disabled.checkin_enabled = false;
    repo.update_group_settings("group", &disabled).await.unwrap();
    process_update(&state, &bot, update(8, 15, "/checkin@MyBot")).await.unwrap();
    assert!(http.calls.lock().unwrap().last().unwrap()["text"].as_str().unwrap().contains("尚未开启签到"));
    assert!(repo.list_points_ledger("group",Some(15),100).await.unwrap().is_empty());
    let mut changed = group.settings.clone();
    changed.points_levels = vec![teleops_core::models::PointsLevel {label:"新标签".into(), min_points:0}];
    repo.update_group_settings("group", &changed).await.unwrap();
    process_update(&state, &bot, update(9, 11, "/level@MyBot")).await.unwrap();
    let text = http.calls.lock().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
    assert!(text.contains("新标签"));
    assert!(text.contains("已达到最高等级"));
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn keyword_rewards_support_captions_and_single_characters_with_shared_limits() {
    let path = std::env::temp_dir().join(format!("teleops-keyword-engine-{}.db", Uuid::new_v4()));
    let repo = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let http = Arc::new(FakeTelegram::default());
    let secret = "test-secret";
    let state = AppState { storage:repo.clone(), http, app_secret:secret.into(), public_url:String::new() };
    let bot = BotRecord { id:"bot".into(), owner_user_id:"owner".into(), name:"Bot".into(), username:"MyBot".into(),
        tg_bot_id:123, token_encrypted:encrypt_aes_gcm(secret,"test-token").unwrap(), webhook_secret:"test".into(),
        webhook_url:String::new(), mode:"polling".into(), is_active:true, last_error:None, created_at:1, updated_at:1 };
    let mut settings = GroupSettings { msg_points_enabled:false, keyword_points_enabled:true,
        keyword_points_list:"晒单，打卡,盈".into(), keyword_points_amount:5,
        msg_points_cooldown_secs:60, msg_points_daily_cap:10, ..GroupSettings::default() };
    let group = GroupRecord { id:"group".into(), bot_id:"bot".into(), tg_chat_id:-1001234567890,
        title:"Group".into(), chat_type:"supergroup".into(), is_forum:false, is_active:true,
        settings:settings.clone(), created_at:1, updated_at:1 };
    repo.upsert_group(&group).await.unwrap();

    process_update(&state, &bot, update(101, 11, "晒单")).await.unwrap();
    process_update(&state, &bot, update(101, 11, "晒单")).await.unwrap();
    process_update(&state, &bot, update(102, 11, "打卡")).await.unwrap();
    assert_eq!(repo.get_member("group",11).await.unwrap().unwrap().points, 5);
    assert_eq!(repo.list_points_ledger("group",Some(11),100).await.unwrap().len(),1);

    // Telegram message IDs are scoped by chat, so another group can award
    // the same user and message ID without colliding with the first group.
    let mut other_group = group.clone();
    other_group.id = "group-2".into();
    other_group.tg_chat_id = -1001234567891;
    repo.upsert_group(&other_group).await.unwrap();
    let mut other_update = update(101, 11, "晒单");
    other_update.message.as_mut().unwrap().chat.id = other_group.tg_chat_id;
    process_update(&state, &bot, other_update).await.unwrap();
    assert_eq!(repo.get_member("group-2",11).await.unwrap().unwrap().points, 5);
    assert_eq!(repo.get_member("group",11).await.unwrap().unwrap().points, 5);

    let mut caption = update(103, 12, "");
    caption.message.as_mut().unwrap().text = None;
    caption.message.as_mut().unwrap().caption = Some("盈".into());
    process_update(&state, &bot, caption).await.unwrap();
    assert_eq!(repo.get_member("group",12).await.unwrap().unwrap().points, 5);

    let mut forwarded = update(104, 13, "晒单");
    forwarded.message.as_mut().unwrap().forward_origin = Some(json!({"type":"hidden_user"}));
    process_update(&state, &bot, forwarded).await.unwrap();
    assert_eq!(repo.get_member("group",13).await.unwrap().unwrap().points, 0);
    assert!(repo.list_points_ledger("group",Some(13),100).await.unwrap().is_empty());

    settings.msg_points_enabled = true;
    settings.msg_points_amount = 2;
    settings.msg_points_cooldown_secs = 0;
    settings.msg_points_daily_cap = 6;
    repo.update_group_settings("group", &settings).await.unwrap();
    process_update(&state, &bot, update(105, 14, "晒单")).await.unwrap();
    assert_eq!(repo.get_member("group",14).await.unwrap().unwrap().points, 6);
    let rows = repo.list_points_ledger("group",Some(14),100).await.unwrap();
    assert_eq!(rows.len(),1);
    assert_eq!(rows[0].source,"keyword");
    assert_eq!(rows[0].delta,6);
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}
