//! These tests use fake Telegram and an isolated SQLite database only.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use teleops_core::{
    api::{bot_group_sync::{sync_group, SyncGroupReq}, groups::{get_channel, remove_group, update_channel_title, ChannelTextReq},
        lotteries::{create_lottery, preview_lottery, CreateLotteryReq, PreviewLotteryReq}, middleware::AuthUser},
    crypto::{encrypt_aes_gcm, JwtClaims}, engine::process_update,
    error::{AppError, AppResult}, models::{BotRecord, GroupRecord, GroupSettings},
    state::AppState, telegram::Update, traits::{HttpClient, StorageRepo},
};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram { calls: Mutex<Vec<(String, Value)>> }
#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let method = url.rsplit('/').next().unwrap();
        self.calls.lock().unwrap().push((method.to_owned(), body.clone()));
        match method {
            "getMe" => Ok(json!({"ok":true,"result":{"id":900,"is_bot":true,"first_name":"Bot"}})),
            "getChat" => Ok(json!({"ok":true,"result":{"id":body["chat_id"],"type":"channel","title":"Channel","description":"Intro"}})),
            "getChatMember" => {
                let id = body["user_id"].as_i64().unwrap();
                Ok(json!({"ok":true,"result":{"status":if id == 1 || id == 900 {"administrator"} else {"member"},
                    "can_change_info":id == 900,"user":{"id":id,"is_bot":id == 900,"first_name":"User"}}}))
            }
            "sendMessage" => Ok(json!({"ok":true,"result":{"message_id":123,"date":1,"chat":{"id":body["chat_id"],"type":"private"}}})),
            "answerCallbackQuery" | "setChatTitle" | "setChatDescription" => Ok(json!({"ok":true,"result":true})),
            _ => Err(AppError::Telegram(format!("unexpected test method: {method}"))),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected GET".into())) }
}

fn auth(id: &str) -> AuthUser {
    AuthUser(JwtClaims{sub:id.into(),username:id.into(),role:"tenant_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)})
}

async fn fixture() -> (AppState, Arc<SqliteStorage>, Arc<FakeTelegram>, BotRecord, GroupRecord, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("teleops-requested-{}.db", Uuid::new_v4()));
    let repo = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let http = Arc::new(FakeTelegram::default());
    let bot = BotRecord{id:"bot".into(),owner_user_id:"owner".into(),name:"Bot".into(),username:"TestBot".into(),tg_bot_id:900,
        token_encrypted:encrypt_aes_gcm("secret", "token").unwrap(),webhook_secret:"s".into(),webhook_url:String::new(),
        mode:"webhook".into(),is_active:true,last_error:None,created_at:1,updated_at:1};
    repo.create_bot(&bot).await.unwrap();
    let group = GroupRecord{id:"group".into(),bot_id:"bot".into(),tg_chat_id:-100,title:"Group".into(),chat_type:"supergroup".into(),
        is_forum:false,is_active:true,settings:GroupSettings::default(),created_at:1,updated_at:1};
    repo.upsert_group(&group).await.unwrap();
    let state = AppState{storage:repo.clone(),http:http.clone(),app_secret:"secret".into(),public_url:String::new()};
    (state, repo, http, bot, group, path)
}

#[tokio::test]
async fn anonymous_admin_points_are_audited_and_checkin_uses_real_callback_user() {
    let (state, repo, http, bot, group, path) = fixture().await;
    let anonymous = |id, text: &str, sender_id| -> Update { serde_json::from_value(json!({"update_id":id,"message":{
        "message_id":id,"date":1,"text":text,"chat":{"id":-100,"type":"supergroup","title":"Group"},
        "from":{"id":1087968824,"is_bot":true,"first_name":"GroupAnonymousBot"},
        "sender_chat":{"id":sender_id,"type":if sender_id == -100 {"supergroup"} else {"channel"}},
        "reply_to_message":{"message_id":7,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"is_bot":false,"first_name":"Member"}}
    }})).unwrap() };
    process_update(&state, &bot, anonymous(10,"加积分 7 奖励",-100)).await.unwrap();
    process_update(&state, &bot, anonymous(10,"加积分 7 奖励",-100)).await.unwrap();
    process_update(&state, &bot, anonymous(11,"加积分 50",-200)).await.unwrap();
    assert_eq!(repo.get_member(&group.id,2).await.unwrap().unwrap().points,7);
    let ledger = repo.list_points_ledger(&group.id,Some(2),100).await.unwrap();
    assert_eq!(ledger.iter().filter(|l|l.source == "admin_group_adjust").count(),1);
    assert!(ledger.iter().any(|l|l.remark.contains("匿名管理员")));
    process_update(&state, &bot, anonymous(12,"签到",-100)).await.unwrap();
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="sendMessage" && body["reply_markup"]["inline_keyboard"][0][0]["callback_data"]=="anonymous:checkin"));
    let callback = |id, user| -> Update { serde_json::from_value(json!({"update_id":id,"callback_query":{
        "id":format!("cb{id}"),"from":{"id":user,"is_bot":false,"first_name":"User"},"data":"anonymous:checkin",
        "message":{"message_id":123,"date":1,"chat":{"id":-100,"type":"supergroup"}}
    }})).unwrap() };
    process_update(&state, &bot, callback(13,2)).await.unwrap(); // ordinary member cannot claim an admin prompt
    assert_eq!(repo.get_member(&group.id,2).await.unwrap().unwrap().total_checkins,0);
    process_update(&state, &bot, callback(14,1)).await.unwrap();
    process_update(&state, &bot, callback(15,1)).await.unwrap();
    assert_eq!(repo.get_member(&group.id,1).await.unwrap().unwrap().total_checkins,1);
    assert!(repo.get_member(&group.id,1087968824).await.unwrap().is_none());
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn preview_only_reaches_group_admin_and_never_creates_or_enrolls() {
    let (state, repo, http, bot, group, path) = fixture().await;
    let request = |admin: &str| -> PreviewLotteryReq { serde_json::from_value(json!({
        "group_id":group.id,"title":"测试活动","prize":"礼品","cost_points":5,
        "admin_tg_user_id":admin,"conditions":{"join_command":"报名","announcement_template":"<b>{title}</b> {conditions}"}
    })).unwrap() };
    assert!(matches!(preview_lottery(State(state.clone()),auth("other"),Json(request("1"))).await,Err(AppError::Forbidden(_))));
    assert!(matches!(preview_lottery(State(state.clone()),auth("owner"),Json(request("2"))).await,Err(AppError::Forbidden(_))));
    let _ = preview_lottery(State(state.clone()),auth("owner"),Json(request("1"))).await.unwrap();
    assert!(repo.list_lotteries(Some(&group.id),None).await.unwrap().is_empty());
    let calls = http.calls.lock().unwrap();
    let sent = &calls.iter().find(|(method,_)|method=="sendMessage").unwrap().1;
    assert_eq!(sent["chat_id"],1);
    assert!(sent["text"].as_str().unwrap().contains("测试活动"));
    assert_eq!(sent["reply_markup"]["inline_keyboard"][0][0]["callback_data"],"lottery:preview");
    drop(calls);
    let click: Update = serde_json::from_value(json!({"update_id":1,"callback_query":{"id":"preview","from":{"id":1,"is_bot":false,"first_name":"Admin"},"data":"lottery:preview","message":{"message_id":123,"date":1,"chat":{"id":1,"type":"private"}}}})).unwrap();
    process_update(&state,&bot,click).await.unwrap();
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="answerCallbackQuery" && body["text"].as_str().unwrap().contains("不会报名")));
    assert!(repo.list_lotteries(Some(&group.id),None).await.unwrap().is_empty());
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn lottery_publication_uses_selected_group_and_rejects_mismatched_targets() {
    use teleops_core::engine::lottery::publish_lottery_to_group;
    let (state, repo, http, bot, group, path) = fixture().await;
    let mut other = group.clone();
    other.id = "other".into(); other.title = "Other".into(); other.tg_chat_id = -200;
    repo.upsert_group(&other).await.unwrap();
    let req: CreateLotteryReq = serde_json::from_value(json!({"group_id":group.id,"title":"测试活动","prize":"礼品"})).unwrap();
    let Json(result) = create_lottery(State(state.clone()),auth("owner"),Json(req)).await.unwrap();
    assert!(result["warning"].is_null());
    let mut saved = repo.get_lottery(result["lottery"]["id"].as_str().unwrap()).await.unwrap().unwrap();
    assert_eq!(saved.group_id, group.id);
    assert_eq!(saved.tg_chat_id, group.tg_chat_id);
    assert_eq!(http.calls.lock().unwrap().iter().find(|(method,_)|method=="sendMessage").unwrap().1["chat_id"],group.tg_chat_id);
    http.calls.lock().unwrap().clear();
    saved.tg_chat_id = other.tg_chat_id;
    assert!(matches!(publish_lottery_to_group(&state,&bot,&mut saved).await,Err(AppError::Conflict(_))));
    assert!(http.calls.lock().unwrap().is_empty());
    saved.tg_chat_id = group.tg_chat_id;
    saved.bot_id = "other-bot".into();
    assert!(matches!(publish_lottery_to_group(&state,&bot,&mut saved).await,Err(AppError::Conflict(_))));
    assert!(http.calls.lock().unwrap().is_empty());
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn channels_can_be_managed_removed_and_explicitly_restored_without_erasing_history() {
    let (state, repo, http, _bot, group, path) = fixture().await;
    let mut channel = group.clone(); channel.id="channel".into(); channel.tg_chat_id=-200; channel.chat_type="channel".into();
    repo.upsert_group(&channel).await.unwrap();
    assert!(get_channel(State(state.clone()),auth("other"),Path(channel.id.clone())).await.is_err());
    let Json(info) = get_channel(State(state.clone()),auth("owner"),Path(channel.id.clone())).await.unwrap();
    assert_eq!(info["channel"]["description"],"Intro"); assert_eq!(info["can_edit"],true);
    let _ = update_channel_title(State(state.clone()),auth("owner"),Path(channel.id.clone()),Json(ChannelTextReq{text:"Updated".into()})).await.unwrap();
    assert_eq!(repo.get_group(&channel.id).await.unwrap().unwrap().title,"Updated");
    let _ = remove_group(State(state.clone()),auth("owner"),Path(channel.id.clone())).await.unwrap();
    assert!(get_channel(State(state.clone()),auth("owner"),Path(channel.id.clone())).await.is_err());
    assert!(repo.update_group_settings(&channel.id,&channel.settings).await.is_err());
    assert!(repo.get_group(&channel.id).await.unwrap().unwrap().settings.removed_from_management);
    repo.set_group_membership("bot",-200,true).await.unwrap();
    assert!(repo.get_group(&channel.id).await.unwrap().unwrap().settings.removed_from_management);
    let _ = sync_group(State(state.clone()),auth("owner"),Path("bot".into()),Json(SyncGroupReq{chat_id:"-200".into()})).await.unwrap();
    let restored=repo.get_group(&channel.id).await.unwrap().unwrap();
    assert!(!restored.settings.removed_from_management && restored.is_active);
    assert!(http.calls.lock().unwrap().iter().all(|(method,_)| method != "leaveChat" && method != "deleteChat"));
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn inactive_groups_can_be_hidden_but_active_groups_remain_protected() {
    let (state, repo, _http, bot, group, path) = fixture().await;
    assert!(matches!(remove_group(State(state.clone()),auth("owner"),Path(group.id.clone())).await,Err(AppError::BadRequest(_))));
    repo.set_group_membership(&bot.id,group.tg_chat_id,false).await.unwrap();
    assert!(matches!(remove_group(State(state.clone()),auth("other"),Path(group.id.clone())).await,Err(AppError::Forbidden(_))));
    let _ = remove_group(State(state.clone()),auth("owner"),Path(group.id.clone())).await.unwrap();
    assert!(repo.get_group(&group.id).await.unwrap().unwrap().settings.removed_from_management);
    // A later Telegram membership event must not silently re-add the record.
    repo.set_group_membership(&bot.id,group.tg_chat_id,true).await.unwrap();
    assert!(!repo.set_group_bool_setting(&bot.id,&group.id,"checkin_enabled",false).await.unwrap());
    assert!(repo.list_bot_groups_page(&bot.id,0,20).await.unwrap().is_empty());
    assert!(repo.set_group_removed(&bot.id,&group.id,false).await.unwrap());
    assert!(!repo.get_group(&group.id).await.unwrap().unwrap().settings.removed_from_management);
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}
