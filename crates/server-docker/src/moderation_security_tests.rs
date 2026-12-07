//! Exercise Telegram moderation failures against real SQLite and a fake Bot API.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::sync::{Arc, Mutex};
use teleops_core::engine::{engagement::check_and_charge_chat_cost, moderation::{check_message_filters, handle_admin_command}};
use teleops_core::error::{AppError, AppResult};
use teleops_core::models::{GroupRecord, GroupSettings, PointsLedger};
use teleops_core::state::AppState;
use teleops_core::telegram::{Message, TelegramClient, User};
use teleops_core::traits::{HttpClient, StorageRepo};
use uuid::Uuid;

#[derive(Clone, Copy)]
enum Outcome { False, Error, Success }

struct FakeTelegram {
    admin_id: i64,
    can_restrict: bool,
    can_delete: bool,
    outcome: Outcome,
    calls: Mutex<Vec<(String, Value)>>,
}

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let method = url.rsplit('/').next().unwrap_or("").to_string();
        self.calls.lock().unwrap().push((method.clone(), body.clone()));
        match method.as_str() {
            "getChatMember" => Ok(json!({"ok":true,"result":{
                "status":"administrator", "user":{"id":self.admin_id,"first_name":"Admin"},
                "can_restrict_members":self.can_restrict, "can_delete_messages":self.can_delete
            }})),
            "banChatMember" | "unbanChatMember" | "restrictChatMember" | "deleteMessage" => match self.outcome {
                Outcome::False => Ok(json!({"ok":true,"result":false})),
                Outcome::Error => Err(AppError::Telegram("simulated API failure".into())),
                Outcome::Success => Ok(json!({"ok":true,"result":true})),
            },
            "sendMessage" => Ok(json!({"ok":true,"result":{
                "message_id":1,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}
            }})),
            _ => Err(AppError::Telegram("unexpected test API method".into())),
        }
    }
    async fn get_json(&self, _url: &str) -> AppResult<Value> {
        Err(AppError::Telegram("unexpected test API GET".into()))
    }
}

fn group() -> GroupRecord {
    GroupRecord { id:"group".into(), bot_id:"bot".into(), tg_chat_id:-100,
        title:"Test".into(), chat_type:"supergroup".into(), is_forum:false,
        is_active:true, settings:GroupSettings::default(), created_at:1, updated_at:1 }
}

fn message() -> Message {
    serde_json::from_value(json!({"message_id":10,"date":1,
        "chat":{"id":-100,"type":"supergroup"},
        "from":{"id":101,"first_name":"Admin"}})).unwrap()
}

fn sender() -> User {
    serde_json::from_value(json!({"id":101,"first_name":"Admin"})).unwrap()
}

struct CostTelegram { status: &'static str, fail_member_lookup: bool, calls: Mutex<Vec<String>> }

struct LevelTelegram { status: &'static str, calls: Mutex<Vec<(String, Value)>> }
#[async_trait]
impl HttpClient for LevelTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let method=url.rsplit('/').next().unwrap().to_string(); self.calls.lock().unwrap().push((method.clone(),body.clone()));
        match method.as_str() {
            "getChatMember" => Ok(json!({"ok":true,"result":{"status":self.status,"user":{"id":body["user_id"],"first_name":"User"}}})),
            "deleteMessage" => Ok(json!({"ok":true,"result":true})),
            "sendMessage" => Ok(json!({"ok":true,"result":{"message_id":9,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}})),
            _ => Err(AppError::Telegram("unexpected".into())),
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value>{Err(AppError::Telegram("unexpected".into()))}
}

#[tokio::test]
async fn level_whitelist_is_group_scoped_and_does_not_change_moderation_whitelist() {
    use teleops_core::engine::level_content::{enforce,handle_whitelist};
    use teleops_core::models::{BotRecord, LevelContentRule};
    let path=std::env::temp_dir().join(format!("teleops-level-permissions-{}.sqlite",Uuid::new_v4()));
    let storage=Arc::new(SqliteStorage::connect(&format!("sqlite://{}",path.display())).await.unwrap());
    storage.atomic_adjust_points(&PointsLedger{id:"seed".into(),group_id:"group".into(),tg_user_id:101,delta:1,balance_after:1,source:"seed".into(),remark:String::new(),created_at:1}).await.unwrap();
    let http=Arc::new(LevelTelegram{status:"member",calls:Mutex::new(vec![])});
    let state=AppState{storage:storage.clone(),http:http.clone(),app_secret:"fixture".into(),public_url:String::new()};
    let tg=TelegramClient::new(http.clone(),"token".into());
    let mut g=group(); g.settings.level_content_permissions.enabled=true;
    g.settings.level_content_permissions.rules=vec![LevelContentRule{min_points:0,photos:false,..Default::default()}];
    g.settings.level_content_permissions.notices.insert("photos".into(),"{user} 需要 {required_level} 发图".into());
    let member=storage.get_member("group",101).await.unwrap().unwrap();
    let photo:Message=serde_json::from_value(json!({"message_id":10,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":101,"first_name":"User"},"photo":[{"file_id":"x"}]})).unwrap();
    assert!(enforce(&state,&g,&tg,&photo,&sender(),&member).await.unwrap());
    assert!(http.calls.lock().unwrap().iter().any(|(m,b)|m=="sendMessage" && b["text"].as_str().unwrap().contains("需要 青铜成员 发图")));
    let admin_http=Arc::new(LevelTelegram{status:"administrator",calls:Mutex::new(vec![])});
    let admin_tg=TelegramClient::new(admin_http.clone(),"token".into());
    let command:Message=serde_json::from_value(json!({"message_id":11,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":7,"first_name":"Admin"},"text":"加入白名单","reply_to_message":photo})).unwrap();
    let admin=command.from.as_ref().unwrap();
    let bot:BotRecord=serde_json::from_value(json!({"id":"bot","owner_user_id":"owner","name":"bot","username":"samplebot","tg_bot_id":1,"token_encrypted":"x","webhook_secret":"x","webhook_url":"","mode":"webhook","is_active":true,"created_at":1,"updated_at":1})).unwrap();
    assert!(handle_whitelist(&state,&bot,&g,&admin_tg,&command,Some(admin),false).await.unwrap());
    assert!(storage.has_level_permission_whitelist("group",101).await.unwrap());
    assert!(!storage.has_level_permission_whitelist("other",101).await.unwrap());
    assert!(!storage.get_member("group",101).await.unwrap().unwrap().is_whitelisted);
    assert!(!enforce(&state,&g,&tg,&photo,&sender(),&member).await.unwrap());
    storage.set_level_permission_whitelist("group",101,false,1).await.unwrap();
    assert!(!storage.has_level_permission_whitelist("group",101).await.unwrap());
    drop(state); drop(storage); let _=std::fs::remove_file(path);
}
#[async_trait]
impl HttpClient for CostTelegram {
    async fn post_json(&self, url: &str, _: &Value) -> AppResult<Value> {
        let method = url.rsplit('/').next().unwrap_or("").to_string();
        self.calls.lock().unwrap().push(method.clone());
        match method.as_str() {
            "getChatMember" if self.fail_member_lookup => Err(AppError::Telegram("unavailable".into())),
            "getChatMember" => Ok(json!({"ok":true,"result":{"status":self.status,"user":{"id":101,"first_name":"Test"}}})),
            "deleteMessage" => Ok(json!({"ok":true,"result":true})),
            _ => Err(AppError::Telegram("unexpected test method".into())),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected".into())) }
}

#[tokio::test]
async fn chat_cost_exempts_admin_deduplicates_and_handles_insufficient_balance() {
    let path = std::env::temp_dir().join(format!("teleops-chat-cost-{}.sqlite",Uuid::new_v4()));
    let storage = Arc::new(SqliteStorage::connect(&format!("sqlite://{}",path.display())).await.unwrap());
    let make = |id:&str, delta:i64| PointsLedger { id:id.into(), group_id:"group".into(), tg_user_id:101,
        delta, balance_after:0, source:"seed".into(), remark:String::new(), created_at:1 };
    storage.atomic_adjust_points(&make("cost-seed",12)).await.unwrap();
    let http = Arc::new(CostTelegram { status:"member",fail_member_lookup:false,calls:Mutex::new(vec![]) });
    let state = AppState { storage:storage.clone(),http:http.clone(),app_secret:"fixture".into(),public_url:String::new() };
    let tg = TelegramClient::new(http.clone(),"token".into());
    let mut g = group(); g.settings.chat_cost.enabled=true;
    g.settings.chat_cost.cost_per_message=1; g.settings.chat_cost.cost_with_link=10;
    let mut m = storage.get_member("group",101).await.unwrap().unwrap();
    let mut msg = message(); msg.text=Some("hello".into());
    assert!(!check_and_charge_chat_cost(&state,&g,&tg,&msg,&sender(),&mut m).await.unwrap());
    assert!(!check_and_charge_chat_cost(&state,&g,&tg,&msg,&sender(),&mut m).await.unwrap());
    assert_eq!(storage.get_member("group",101).await.unwrap().unwrap().points,11);
    msg.message_id=11; msg.text=Some("HTTPS://EXAMPLE.COM".into());
    assert!(!check_and_charge_chat_cost(&state,&g,&tg,&msg,&sender(),&mut m).await.unwrap());
    assert_eq!(storage.get_member("group",101).await.unwrap().unwrap().points,1);
    msg.message_id=12;
    assert!(check_and_charge_chat_cost(&state,&g,&tg,&msg,&sender(),&mut m).await.unwrap());
    assert!(http.calls.lock().unwrap().iter().any(|c| c=="deleteMessage"));

    let admin_http=Arc::new(CostTelegram { status:"administrator",fail_member_lookup:false,calls:Mutex::new(vec![]) });
    let admin_tg=TelegramClient::new(admin_http.clone(),"token".into()); msg.message_id=13;
    assert!(!check_and_charge_chat_cost(&state,&g,&admin_tg,&msg,&sender(),&mut m).await.unwrap());
    let failed_http=Arc::new(CostTelegram { status:"member",fail_member_lookup:true,calls:Mutex::new(vec![]) });
    let failed_tg=TelegramClient::new(failed_http.clone(),"token".into()); msg.message_id=14;
    assert!(check_and_charge_chat_cost(&state,&g,&failed_tg,&msg,&sender(),&mut m).await.is_err());
    assert_eq!(storage.get_member("group",101).await.unwrap().unwrap().points,1);
    assert!(!failed_http.calls.lock().unwrap().iter().any(|c| c=="deleteMessage"));
    drop(state); drop(storage); let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn filters_only_query_admin_status_when_a_rule_matches() {
    let path = std::env::temp_dir().join(format!("teleops-filter-admin-{}.sqlite", Uuid::new_v4()));
    let storage = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let db = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
    sqlx::query("INSERT INTO group_members (id,group_id,tg_user_id,points,joined_at,updated_at) VALUES ('member','group',101,0,1,1)")
        .execute(&db).await.unwrap();
    let http = Arc::new(FakeTelegram { admin_id:101, can_restrict:true, can_delete:true, outcome:Outcome::Success, calls:Mutex::new(Vec::new()) });
    let state = AppState { storage:storage.clone(), http:http.clone(), app_secret:"fixture".into(), public_url:String::new() };
    let tg = TelegramClient::new(http.clone(), "test-token".into());
    let mut member = storage.get_member("group", 101).await.unwrap().unwrap();
    let mut g = group();
    g.settings.block_links = true;
    let mut msg = message();
    msg.text = Some("签到".into());
    assert!(!check_message_filters(&state, &g, &tg, &msg, &sender(), &mut member).await.unwrap());
    assert!(http.calls.lock().unwrap().is_empty());
    msg.text = Some("https://example.com".into());
    assert!(!check_message_filters(&state, &g, &tg, &msg, &sender(), &mut member).await.unwrap());
    let calls = http.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "getChatMember");
    drop(calls); drop(db); drop(state); drop(storage); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn moderation_checks_permissions_and_never_reports_failed_actions_as_success() {
    let path = std::env::temp_dir().join(format!("teleops-moderation-{}.sqlite", Uuid::new_v4()));
    let storage = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let db = SqlitePoolOptions::new().max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
    sqlx::query("INSERT INTO group_members (id,group_id,tg_user_id,points,joined_at,updated_at) VALUES ('member','group',202,0,1,1)")
        .execute(&db).await.unwrap();
    for (outcome, cmd, column, initial) in [
        (Outcome::False, "/ban", "is_banned", 0), (Outcome::Error, "/ban", "is_banned", 0),
        (Outcome::False, "/mute", "is_muted", 0), (Outcome::Error, "/mute", "is_muted", 0),
        (Outcome::False, "/unban", "is_banned", 1), (Outcome::Error, "/unban", "is_banned", 1),
        (Outcome::False, "/unmute", "is_muted", 1), (Outcome::Error, "/unmute", "is_muted", 1),
    ] {
        sqlx::query(&format!("UPDATE group_members SET {column}=? WHERE id='member'"))
            .bind(initial).execute(&db).await.unwrap();
        let http = Arc::new(FakeTelegram { admin_id:101, can_restrict:true, can_delete:true, outcome, calls:Mutex::new(Vec::new()) });
        let state = AppState { storage:storage.clone(), http:http.clone(), app_secret:"fixture".into(), public_url:String::new() };
        let tg = TelegramClient::new(http.clone(), "test-token".into());
        assert!(handle_admin_command(&state, &group(), &tg, &message(), &sender(), cmd, "202").await.unwrap());
        let value: i64 = sqlx::query_scalar(&format!("SELECT {column} FROM group_members WHERE id='member'"))
            .fetch_one(&db).await.unwrap();
        assert_eq!(value, initial);
        let calls = http.calls.lock().unwrap();
        let texts: Vec<_> = calls.iter().filter(|(method,_)| method=="sendMessage").filter_map(|(_,v)| v["text"].as_str()).collect();
        assert!(texts.iter().any(|s| s.contains("操作失败")));
        assert!(!texts.iter().any(|s| s.contains("已封禁") || s.contains("已禁言") || s.contains("已解封") || s.contains("已解除")));
    }

    for outcome in [Outcome::False, Outcome::Error] {
        let http = Arc::new(FakeTelegram { admin_id:101, can_restrict:true, can_delete:true, outcome, calls:Mutex::new(Vec::new()) });
        let state = AppState { storage:storage.clone(), http:http.clone(), app_secret:"fixture".into(), public_url:String::new() };
        let tg = TelegramClient::new(http.clone(), "test-token".into());
        handle_admin_command(&state, &group(), &tg, &message(), &sender(), "/kick", "202").await.unwrap();
        let calls = http.calls.lock().unwrap();
        assert!(!calls.iter().any(|(method,_)| method=="unbanChatMember"));
        assert!(!calls.iter().any(|(method,body)| method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("已将")));
    }

    for (admin_id, can_restrict) in [(101,false), (999,true)] {
        let http = Arc::new(FakeTelegram { admin_id, can_restrict, can_delete:true, outcome:Outcome::Success, calls:Mutex::new(Vec::new()) });
        let state = AppState { storage:storage.clone(), http:http.clone(), app_secret:"fixture".into(), public_url:String::new() };
        let tg = TelegramClient::new(http.clone(), "test-token".into());
        handle_admin_command(&state, &group(), &tg, &message(), &sender(), "/ban", "202").await.unwrap();
        assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method=="banChatMember"));
    }

    let http = Arc::new(FakeTelegram { admin_id:101, can_restrict:true, can_delete:false, outcome:Outcome::Success, calls:Mutex::new(Vec::new()) });
    let state = AppState { storage:storage.clone(), http:http.clone(), app_secret:"fixture".into(), public_url:String::new() };
    let tg = TelegramClient::new(http.clone(), "test-token".into());
    let mut reply_message = message();
    reply_message.reply_to_message = Some(Box::new(serde_json::from_value(json!({
        "message_id":11,"date":1,"chat":{"id":-100,"type":"supergroup"},
        "from":{"id":202,"first_name":"Member"}
    })).unwrap()));
    handle_admin_command(&state, &group(), &tg, &reply_message, &sender(), "/dban", "").await.unwrap();
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method=="banChatMember" || method=="deleteMessage"));
    let mut anonymous = message();
    anonymous.sender_chat = Some(serde_json::from_value(json!({"id":-100,"type":"supergroup"})).unwrap());
    handle_admin_command(&state, &group(), &tg, &anonymous, &sender(), "/ban", "202").await.unwrap();
    let mut bot_sender = sender();
    bot_sender.is_bot = true;
    handle_admin_command(&state, &group(), &tg, &message(), &bot_sender, "/ban", "202").await.unwrap();
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)| method=="banChatMember"));
    let audit_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs").fetch_one(&db).await.unwrap();
    assert_eq!(audit_before, 0, "rejected or failed actions must not be audited as successful");
    sqlx::query("UPDATE group_members SET is_banned=0, is_muted=0 WHERE id='member'").execute(&db).await.unwrap();

    let http = Arc::new(FakeTelegram { admin_id:101, can_restrict:true, can_delete:true, outcome:Outcome::Success, calls:Mutex::new(Vec::new()) });
    let state = AppState { storage:storage.clone(), http:http.clone(), app_secret:"fixture".into(), public_url:String::new() };
    let tg = TelegramClient::new(http.clone(), "test-token".into());
    handle_admin_command(&state, &group(), &tg, &message(), &sender(), "/ban", "202").await.unwrap();
    let calls = http.calls.lock().unwrap();
    let ban = calls.iter().find(|(method,_)| method=="banChatMember").unwrap();
    assert_eq!(ban.1["user_id"], 202);
    assert!(ban.1.get("until_date").is_none(), "the numeric target must not become a duration");
    drop(calls);
    let banned: i64 = sqlx::query_scalar("SELECT is_banned FROM group_members WHERE id='member'").fetch_one(&db).await.unwrap();
    assert_eq!(banned, 1);
    let detail: String = sqlx::query_scalar("SELECT detail FROM audit_logs WHERE action='telegram.admin.ban'").fetch_one(&db).await.unwrap();
    assert!(detail.contains("operator_tg_id=101") && detail.contains("target_tg_id=202"));
    assert!(!detail.contains("test-token"));
    drop(state); drop(storage); db.close().await;
    let _ = std::fs::remove_file(path);
}
