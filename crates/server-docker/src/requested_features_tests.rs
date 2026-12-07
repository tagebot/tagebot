//! These tests use fake Telegram and an isolated SQLite database only.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use teleops_core::{
    api::{bot_group_sync::{sync_group, SyncGroupReq}, groups::{get_channel, remove_group, update_channel_title, ChannelTextReq, list_groups, ListGroupsQuery},
        lotteries::{create_lottery, preview_lottery, CreateLotteryReq, PreviewLotteryReq}, middleware::AuthUser,
        users::{grant_group, list_group_grants, revoke_group}},
    crypto::{encrypt_aes_gcm, JwtClaims}, engine::process_update,
    error::{AppError, AppResult}, models::{BotRecord, GroupRecord, GroupSettings},
    state::AppState, telegram::Update, traits::{HttpClient, StorageRepo},
};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram { calls: Mutex<Vec<(String, Value)>> }

struct CurfewTelegram { permissions:Mutex<Value> }
#[async_trait]
impl HttpClient for CurfewTelegram {
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value> {
        match url.rsplit('/').next().unwrap_or("") {
            "getChat"=>Ok(json!({"ok":true,"result":{"id":body["chat_id"],"type":"supergroup","permissions":self.permissions.lock().unwrap().clone()}})),
            "setChatPermissions"=>{*self.permissions.lock().unwrap()=body["permissions"].clone();Ok(json!({"ok":true,"result":true}))},
            _=>Err(AppError::Telegram("unexpected".into())),
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value>{Err(AppError::Telegram("unexpected".into()))}
}

#[tokio::test]
async fn curfew_restores_send_permissions_without_overwriting_other_changes_and_excludes_other_bots() {
    let (mut state,repo,_http,bot,mut group,path)=fixture().await;
    group.settings.curfew.commands_enabled=true;
    let http=Arc::new(CurfewTelegram{permissions:Mutex::new(json!({"can_send_messages":true,"can_send_photos":false,"can_send_videos":true,"can_invite_users":true}))});
    state.http=http.clone();
    assert!(teleops_core::engine::curfew::reconcile(&state,&group,Some(true)).await.unwrap());
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],false);
    let mut other_bot=bot.clone();other_bot.id="other-bot".into();other_bot.tg_bot_id+=1;repo.create_bot(&other_bot).await.unwrap();
    let mut other=group.clone();other.id="other-group".into();other.bot_id=other_bot.id.clone();repo.upsert_group(&other).await.unwrap();
    assert!(matches!(teleops_core::engine::curfew::reconcile(&state,&other,Some(false)).await,Err(AppError::Conflict(_))));
    http.permissions.lock().unwrap()["can_invite_users"]=json!(false);
    assert!(!teleops_core::engine::curfew::reconcile(&state,&group,Some(false)).await.unwrap());
    let permissions=http.permissions.lock().unwrap().clone();
    assert_eq!(permissions["can_send_messages"],true);assert_eq!(permissions["can_send_photos"],false);assert_eq!(permissions["can_send_videos"],true);assert_eq!(permissions["can_invite_users"],false);
    assert!(teleops_core::engine::curfew::reconcile(&state,&group,Some(true)).await.unwrap());
    http.permissions.lock().unwrap()["can_send_photos"]=json!(true);
    assert!(matches!(teleops_core::engine::curfew::reconcile(&state,&group,Some(false)).await,Err(AppError::Conflict(_))));
    assert_eq!(http.permissions.lock().unwrap()["can_send_photos"],true);
    assert_eq!(repo.get_curfew_state(group.tg_chat_id).await.unwrap().unwrap().phase,"on");
    http.permissions.lock().unwrap()["can_send_photos"]=json!(false);
    assert!(!teleops_core::engine::curfew::reconcile(&state,&group,Some(false)).await.unwrap());
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}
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
    repo.grant_group_access(&teleops_core::models::GroupAccessGrant{group_id:group.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let state = AppState{storage:repo.clone(),http:http.clone(),app_secret:"secret".into(),public_url:String::new()};
    (state, repo, http, bot, group, path)
}

#[tokio::test]
async fn administrator_queries_replied_members_points_with_private_feedback() {
    let (state,repo,http,bot,group,path)=fixture().await;
    repo.atomic_adjust_points(&teleops_core::models::PointsLedger{id:"seed-query".into(),group_id:group.id.clone(),tg_user_id:2,delta:77,balance_after:77,source:"test".into(),remark:String::new(),created_at:1}).await.unwrap();
    let update:Update=serde_json::from_value(json!({"update_id":25,"message":{"message_id":25,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":1,"first_name":"Admin"},"text":"查积分","reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap();
    process_update(&state,&bot,update).await.unwrap();
    let calls=http.calls.lock().unwrap();
    let sent=&calls.iter().find(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("77 分")).unwrap().1;
    assert_eq!(sent["ephemeral_message_parameters"]["receiver_user_id"],1);
    assert!(sent.get("reply_to_message_id").is_none());
    drop(calls);drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn ephemeral_admin_adjustments_use_update_id_for_safe_retries() {
    let (state,repo,http,bot,group,path)=fixture().await;
    let make=|update_id|->Update {serde_json::from_value(json!({"update_id":update_id,"message":{"message_id":0,"ephemeral_message_id":7,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":1,"first_name":"Admin"},"text":"/addpoints 10","reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap()};
    process_update(&state,&bot,make(31)).await.unwrap();
    process_update(&state,&bot,make(32)).await.unwrap();
    process_update(&state,&bot,make(32)).await.unwrap();
    assert_eq!(repo.get_member(&group.id,2).await.unwrap().unwrap().points,20);
    let calls=http.calls.lock().unwrap();
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().is_some_and(|s|s.contains("用户 User 的积分")) && body["ephemeral_message_parameters"]["receiver_user_id"]==1));
    drop(calls);drop(state);drop(repo);let _=std::fs::remove_file(path);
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
    let (state, repo, http, bot, mut group, path) = fixture().await;
    // The command lock is process-wide; independent SQLite fixtures need
    // different group IDs when cargo runs tests concurrently.
    group.id=format!("publication-{}",Uuid::new_v4()); group.tg_chat_id=-101;
    repo.upsert_group(&group).await.unwrap();
    repo.grant_group_access(&teleops_core::models::GroupAccessGrant{group_id:group.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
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
async fn group_grant_management_requires_super_admin_and_is_scoped() {
    use teleops_core::models::User;
    let (state, repo, _http, _bot, group, path) = fixture().await;
    let user = User { id:"operator".into(), username:"operator".into(), password_hash:"hash".into(), role:"group_mod".into(), totp_secret:None, totp_enabled:false, telegram_id:None, is_active:true, created_at:1, updated_at:1 };
    repo.create_user(&user).await.unwrap();
    let super_admin = AuthUser(JwtClaims{sub:"root".into(),username:"root".into(),role:"super_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)});
    let ids = || Path((user.id.clone(),group.id.clone()));
    assert!(matches!(grant_group(State(state.clone()),auth("owner"),ids()).await,Err(AppError::Forbidden(_))));
    assert!(repo.list_group_access_grants(&user.id).await.unwrap().is_empty());
    let _ = grant_group(State(state.clone()),super_admin.clone(),ids()).await.unwrap();
    let _ = grant_group(State(state.clone()),super_admin.clone(),ids()).await.unwrap();
    let Json(list) = list_group_grants(State(state.clone()),super_admin.clone(),Path(user.id.clone())).await.unwrap();
    assert_eq!(list["grants"].as_array().unwrap().len(),1);
    assert_eq!(list["grants"][0]["group_id"],group.id);
    let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect(&format!("sqlite://{}",path.display())).await.unwrap();
    sqlx::query("CREATE TRIGGER reject_grant_audit BEFORE INSERT ON audit_logs BEGIN SELECT RAISE(ABORT, 'audit failure'); END").execute(&db).await.unwrap();
    assert!(revoke_group(State(state.clone()),super_admin.clone(),ids()).await.is_err());
    assert_eq!(repo.list_group_access_grants(&user.id).await.unwrap().len(),1);
    sqlx::query("DROP TRIGGER reject_grant_audit").execute(&db).await.unwrap();
    let _ = revoke_group(State(state.clone()),super_admin,ids()).await.unwrap();
    assert!(repo.list_group_access_grants(&user.id).await.unwrap().is_empty());
    db.close().await;
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn shared_bot_exposes_only_granted_groups_and_revocation_takes_effect() {
    use teleops_core::api::{bots::{create_bot, list_bots, CreateBotReq}, middleware::ensure_group_access, users::dashboard_stats};
    use axum::extract::Query;
    let (state, repo, _http, _bot, group, path) = fixture().await;
    let mut other = group.clone(); other.id="other-group".into(); other.tg_chat_id=-200; other.title="Other".into();
    repo.upsert_group(&other).await.unwrap();
    assert!(ensure_group_access(&state,&auth("owner"),&group.id).await.is_ok());
    assert!(matches!(ensure_group_access(&state,&auth("owner"),&other.id).await,Err(AppError::Forbidden(_))));
    let Json(list) = list_groups(State(state.clone()),auth("owner"),Query(ListGroupsQuery{bot_id:Some("bot".into())})).await.unwrap();
    assert_eq!(list["groups"].as_array().unwrap().len(),1);
    assert_eq!(list["groups"][0]["id"],group.id);
    assert_eq!(list["groups"][0]["bot_username"],"TestBot");
    let Json(bots) = list_bots(State(state.clone()),auth("owner")).await.unwrap();
    assert_eq!(bots["bots"].as_array().unwrap().len(),1);
    assert!(bots["bots"][0].get("webhook_url").is_none());
    let Json(stats) = dashboard_stats(State(state.clone()),auth("owner")).await.unwrap();
    assert_eq!(stats["stats"]["total_groups"],1);
    let req: CreateBotReq = serde_json::from_value(json!({"name":"test","token":"fake","skip_verify":true})).unwrap();
    assert!(matches!(create_bot(State(state.clone()),auth("owner"),Json(req)).await,Err(AppError::Forbidden(_))));
    repo.revoke_group_access("owner",&group.id).await.unwrap();
    assert!(matches!(ensure_group_access(&state,&auth("owner"),&group.id).await,Err(AppError::Forbidden(_))));
    let Json(empty) = list_groups(State(state.clone()),auth("owner"),Query(ListGroupsQuery{bot_id:None})).await.unwrap();
    assert_eq!(empty["groups"].as_array().unwrap().len(),0);
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn same_telegram_group_can_use_multiple_bots_with_separate_permissions_and_points() {
    use teleops_core::models::{GroupAccessGrant, PointsLedger};
    use teleops_core::api::middleware::ensure_group_access;
    let (state, repo, _http, bot, group, path) = fixture().await;
    let mut second = bot.clone(); second.id = "second-bot".into(); second.tg_bot_id = 901; second.username = "SecondBot".into();
    repo.create_bot(&second).await.unwrap();
    let mut other = group.clone(); other.id = "same-chat-second-bot".into(); other.bot_id = second.id.clone();
    repo.upsert_group(&other).await.unwrap();
    assert!(matches!(ensure_group_access(&state,&auth("owner"),&other.id).await,Err(AppError::Forbidden(_))));
    repo.grant_group_access(&GroupAccessGrant{group_id:other.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let make_entry = |id: &str, group_id: &str, delta| PointsLedger{id:id.into(),group_id:group_id.into(),tg_user_id:77,delta,balance_after:0,source:"test".into(),remark:String::new(),created_at:1};
    repo.atomic_adjust_points(&make_entry("a",&group.id,10)).await.unwrap();
    repo.atomic_adjust_points(&make_entry("b",&other.id,25)).await.unwrap();
    assert_eq!(repo.get_member(&group.id,77).await.unwrap().unwrap().points,10);
    assert_eq!(repo.get_member(&other.id,77).await.unwrap().unwrap().points,25);
    let update = || -> Update { serde_json::from_value(json!({"update_id":100,"message":{"message_id":100,"date":1,"text":"签到","chat":{"id":-100,"type":"supergroup","title":"Group"},"from":{"id":77,"is_bot":false,"first_name":"Member"}}})).unwrap() };
    process_update(&state,&bot,update()).await.unwrap();
    process_update(&state,&second,update()).await.unwrap();
    process_update(&state,&bot,update()).await.unwrap();
    process_update(&state,&second,update()).await.unwrap();
    assert_eq!(repo.get_member(&group.id,77).await.unwrap().unwrap().total_checkins,1);
    assert_eq!(repo.get_member(&other.id,77).await.unwrap().unwrap().total_checkins,1);
    assert_eq!(repo.list_groups(None,Some("owner")).await.unwrap().len(),2);
    let (first, second) = (ensure_group_access(&state,&auth("owner"),&group.id).await.unwrap(),ensure_group_access(&state,&auth("owner"),&other.id).await.unwrap());
    assert_ne!(first.1.id,second.1.id);
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn lottery_list_is_bound_to_internal_group_and_bot_for_admins_and_operators() {
    use teleops_core::api::lotteries::{list_lotteries, LotteryQuery};
    use teleops_core::models::{GroupAccessGrant, Lottery};
    use axum::extract::Query;
    let (state, repo, _http, bot, mut group, path) = fixture().await;
    group.id=format!("lottery-scope-{}",Uuid::new_v4()); group.tg_chat_id=-101;
    repo.upsert_group(&group).await.unwrap();
    repo.grant_group_access(&GroupAccessGrant{group_id:group.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let mut second_bot = bot.clone(); second_bot.id="bot-b".into(); second_bot.tg_bot_id=901;
    repo.create_bot(&second_bot).await.unwrap();
    let mut other=group.clone(); other.id=format!("{}-other",group.id); other.bot_id=second_bot.id.clone();
    repo.upsert_group(&other).await.unwrap();
    repo.grant_group_access(&GroupAccessGrant{group_id:other.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let req = |gid: &str, title: &str| -> CreateLotteryReq { serde_json::from_value(json!({"group_id":gid,"title":title,"prize":"礼物"})).unwrap() };
    let Json(first)=create_lottery(State(state.clone()),auth("owner"),Json(req(&group.id,"A活动"))).await.unwrap();
    let _=create_lottery(State(state.clone()),auth("owner"),Json(req(&other.id,"B活动"))).await.unwrap();
    let mut bad: Lottery=serde_json::from_value(first["lottery"].clone()).unwrap();
    bad.id="broken-cross-bot".into(); bad.bot_id=second_bot.id.clone(); bad.title="错误归属".into();
    repo.create_lottery(&bad).await.unwrap();
    let root=AuthUser(JwtClaims{sub:"root".into(),username:"root".into(),role:"super_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)});
    for who in [root,auth("owner")] {
        let Json(a)=list_lotteries(State(state.clone()),who.clone(),Query(LotteryQuery{group_id:Some(group.id.clone())})).await.unwrap();
        let Json(b)=list_lotteries(State(state.clone()),who,Query(LotteryQuery{group_id:Some(other.id.clone())})).await.unwrap();
        assert_eq!(a["lotteries"].as_array().unwrap().len(),1);
        assert_eq!(a["lotteries"][0]["title"],"A活动");
        assert_eq!(b["lotteries"].as_array().unwrap().len(),1);
        assert_eq!(b["lotteries"][0]["title"],"B活动");
    }
    drop(state); drop(repo); let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn redemption_cannot_be_redeemed_from_a_different_selected_group() {
    use teleops_core::api::mall::{use_redemption_code, UseCodeReq};
    use teleops_core::models::{GroupAccessGrant, MallRedemption};
    let (state, repo, _http, _bot, group, path) = fixture().await;
    let mut other=group.clone();other.id="group-b".into();other.tg_chat_id=-200;repo.upsert_group(&other).await.unwrap();
    repo.grant_group_access(&GroupAccessGrant{group_id:other.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let redemption=MallRedemption{id:"redemption".into(),item_id:"item".into(),item_title:"gift".into(),group_id:group.id.clone(),tg_user_id:7,display_name:"user".into(),cost_points:1,redeem_code:"CODE-123".into(),status:"pending".into(),used_by:String::new(),used_at:None,created_at:1};
    repo.create_redemption(&redemption).await.unwrap();
    let req = |group_id: &str| UseCodeReq{code:"CODE-123".into(),group_id:Some(group_id.into())};
    assert!(matches!(use_redemption_code(State(state.clone()),auth("owner"),Json(req(&other.id))).await,Err(AppError::BadRequest(_))));
    assert_eq!(repo.get_redemption_by_code("CODE-123").await.unwrap().unwrap().status,"pending");
    let _=use_redemption_code(State(state.clone()),auth("owner"),Json(req(&group.id))).await.unwrap();
    assert_eq!(repo.get_redemption_by_code("CODE-123").await.unwrap().unwrap().status,"used");
    drop(state); drop(repo); let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn channels_can_be_managed_removed_and_explicitly_restored_without_erasing_history() {
    let (state, repo, http, _bot, group, path) = fixture().await;
    let mut channel = group.clone(); channel.id="channel".into(); channel.tg_chat_id=-200; channel.chat_type="channel".into();
    repo.upsert_group(&channel).await.unwrap();
    repo.grant_group_access(&teleops_core::models::GroupAccessGrant{group_id:channel.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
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
    let _ = sync_group(State(state.clone()),AuthUser(JwtClaims{sub:"root".into(),username:"root".into(),role:"super_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)}),Path("bot".into()),Json(SyncGroupReq{chat_id:"-200".into()})).await.unwrap();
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
