//! These tests use fake Telegram and an isolated SQLite database only.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tagebot_core::{
    api::{bot_group_sync::{sync_group, SyncGroupReq}, groups::{get_channel, remove_group, update_channel_title, ChannelTextReq, list_groups, ListGroupsQuery},
        lotteries::{create_lottery, delete_lottery_record, preview_lottery, CreateLotteryReq, PreviewLotteryReq}, middleware::AuthUser,
        users::{grant_group, list_group_grants, revoke_group}},
    crypto::{encrypt_aes_gcm, JwtClaims}, engine::process_update,
    error::{AppError, AppResult}, models::{BotRecord, GroupRecord, GroupSettings},
    state::AppState, telegram::Update, traits::{HttpClient, StorageRepo},
};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram { calls: Mutex<Vec<(String, Value)>> }

struct CurfewTelegram { permissions:Mutex<Value> }

#[derive(Default)]
struct AiMissingReplyTelegram { calls:Mutex<Vec<(String,Value)>>, sends:std::sync::atomic::AtomicUsize }
#[async_trait]
impl HttpClient for AiMissingReplyTelegram {
    async fn post_ai_json(&self,_:&str,_:&str,_:&Value)->AppResult<Value>{Ok(json!({"choices":[{"message":{"content":"AI 结果"}}]}))}
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value>{
        let method=url.rsplit('/').next().unwrap_or("");self.calls.lock().unwrap().push((method.into(),body.clone()));
        if method=="sendMessage" {
            if self.sends.fetch_add(1,std::sync::atomic::Ordering::SeqCst)==0 {return Ok(json!({"ok":false,"description":"Bad Request: message to be replied not found"}));}
            return Ok(json!({"ok":true,"result":{"message_id":999,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}}));
        }
        Err(AppError::Telegram("unexpected method".into()))
    }
    async fn get_json(&self,_:&str)->AppResult<Value>{Err(AppError::Telegram("unexpected".into()))}
}

#[derive(Default)]
struct FeedbackFailureTelegram { calls:Mutex<Vec<(String,Value)>> }

#[derive(Default)]
struct EphemeralFeedbackTelegram { calls:Mutex<Vec<(String,Value)>> }
#[async_trait]
impl HttpClient for EphemeralFeedbackTelegram {
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value> {
        let method=url.rsplit('/').next().unwrap_or("");
        self.calls.lock().unwrap().push((method.into(),body.clone()));
        match method {
            "getChatMember"=>{let id=body["user_id"].as_i64().unwrap();Ok(json!({"ok":true,"result":{"status":if id==1 {"administrator"} else {"member"},"user":{"id":id,"first_name":"User"}}}))},
            "sendMessage"=>Ok(json!({"ok":true,"result":{"message_id":0,"ephemeral_message_id":45,"receiver_user":{"id":1,"first_name":"Admin"},"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}})),
            _=>Err(AppError::Telegram("unexpected".into())),
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value>{Err(AppError::Telegram("unexpected".into()))}
}
#[async_trait]
impl HttpClient for FeedbackFailureTelegram {
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value> {
        let method=url.rsplit('/').next().unwrap_or("");
        self.calls.lock().unwrap().push((method.into(),body.clone()));
        match method {
            "getChatMember"=>{let id=body["user_id"].as_i64().unwrap();Ok(json!({"ok":true,"result":{"status":if id==1 {"administrator"} else {"member"},"user":{"id":id,"first_name":"User"}}}))},
            "sendMessage" if body.get("ephemeral_message_parameters").is_some() || body["chat_id"]==1=>Err(AppError::Telegram("injected delivery failure".into())),
            "sendMessage"=>Ok(json!({"ok":true,"result":{"message_id":789,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}})),
            "answerCallbackQuery"=>Ok(json!({"ok":true,"result":true})),
            _=>Err(AppError::Telegram("unexpected".into())),
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value>{Err(AppError::Telegram("unexpected".into()))}
}

struct CurfewCommandTelegram {
    permissions:Mutex<Value>, calls:Mutex<Vec<(String,Value)>>,
    fail_permission:std::sync::atomic::AtomicBool, fail_public_notice:std::sync::atomic::AtomicBool,
}
#[async_trait]
impl HttpClient for CurfewCommandTelegram {
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value> {
        use std::sync::atomic::Ordering;
        let method=url.rsplit('/').next().unwrap_or("").to_string();
        self.calls.lock().unwrap().push((method.clone(),body.clone()));
        match method.as_str() {
            "getChat"=>Ok(json!({"ok":true,"result":{"id":body["chat_id"],"type":"supergroup","permissions":self.permissions.lock().unwrap().clone()}})),
            "getChatMember"=>{let id=body["user_id"].as_i64().unwrap();Ok(json!({"ok":true,"result":{"status":if id==1 {"administrator"} else {"member"},"user":{"id":id,"first_name":"User"}}}))},
            "setChatPermissions" if self.fail_permission.load(Ordering::SeqCst)=>Err(AppError::Telegram("missing restrict permission".into())),
            "setChatPermissions"=>{*self.permissions.lock().unwrap()=body["permissions"].clone();Ok(json!({"ok":true,"result":true}))},
            "sendMessage" if body.get("ephemeral_message_parameters").is_none() && self.fail_public_notice.load(Ordering::SeqCst)=>Err(AppError::Telegram("cannot send group announcement".into())),
            "sendMessage"=>Ok(json!({"ok":true,"result":{"message_id":123,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}})),
            _=>Err(AppError::Telegram(format!("unexpected {method}"))),
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value>{Err(AppError::Telegram("unexpected".into()))}
}

fn curfew_update(id:i64,text:&str,user_id:i64,anonymous:bool)->Update {
    serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,"text":text,"message_thread_id":8,
        "chat":{"id":-100,"type":"supergroup"},"from":{"id":if anonymous {1087968824} else {user_id},"is_bot":anonymous,"first_name":"User"},
        "sender_chat":if anonymous {Some(json!({"id":-100,"type":"supergroup"}))} else {None}}})).unwrap()
}

#[tokio::test]
async fn curfew_group_commands_publish_status_for_real_and_anonymous_admins() {
    let (mut state,repo,_http,bot,mut group,path)=fixture().await;
    group.settings.curfew.commands_enabled=true;
    repo.update_group_settings(&group.id,&group.settings).await.unwrap();
    let http=Arc::new(CurfewCommandTelegram{permissions:Mutex::new(json!({"can_send_messages":true,"can_send_photos":true})),calls:Mutex::new(vec![]),fail_permission:false.into(),fail_public_notice:false.into()});
    state.http=http.clone();
    process_update(&state,&bot,curfew_update(201,"下课",1,false)).await.unwrap();
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],false);
    {
        let calls=http.calls.lock().unwrap();
        let notice=&calls.iter().find(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("当前为下课状态")).unwrap().1;
        assert!(notice.get("ephemeral_message_parameters").is_none());
        assert!(notice["text"].as_str().unwrap().contains("请上课后再来"));
        assert_eq!(notice["message_thread_id"],8);
    }
    process_update(&state,&bot,curfew_update(202,"上课",1,false)).await.unwrap();
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],true);
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="sendMessage" && body.get("ephemeral_message_parameters").is_none() && body["text"].as_str().unwrap_or("").contains("当前已上课")));
    process_update(&state,&bot,curfew_update(203,"下课",0,true)).await.unwrap();
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],false);
    process_update(&state,&bot,curfew_update(204,"上课",0,true)).await.unwrap();
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],true);
    assert_eq!(http.calls.lock().unwrap().iter().filter(|(method,body)|method=="sendMessage" && body.get("ephemeral_message_parameters").is_none()).count(),4);
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn curfew_command_explains_disabled_configuration_and_never_claims_a_failed_change() {
    use std::sync::atomic::Ordering;
    let (mut state,repo,_http,bot,mut group,path)=fixture().await;
    let http=Arc::new(CurfewCommandTelegram{permissions:Mutex::new(json!({"can_send_messages":true})),calls:Mutex::new(vec![]),fail_permission:false.into(),fail_public_notice:false.into()});
    state.http=http.clone();
    process_update(&state,&bot,curfew_update(301,"下课",1,false)).await.unwrap();
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("尚未启用") && body["ephemeral_message_parameters"]["receiver_user_id"]==1));
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)|method=="setChatPermissions"));
    group.settings.curfew.commands_enabled=true;repo.update_group_settings(&group.id,&group.settings).await.unwrap();
    http.fail_permission.store(true,Ordering::SeqCst);
    process_update(&state,&bot,curfew_update(302,"下课",1,false)).await.unwrap();
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],true);
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("操作失败") && body["ephemeral_message_parameters"]["receiver_user_id"]==1));
    assert!(!http.calls.lock().unwrap().iter().any(|(method,body)|method=="sendMessage" && body.get("ephemeral_message_parameters").is_none()));
    // A later retry can finish the prepared transition; a failed announcement
    // is reported privately without rolling back the already-applied curfew.
    http.fail_permission.store(false,Ordering::SeqCst);http.fail_public_notice.store(true,Ordering::SeqCst);
    process_update(&state,&bot,curfew_update(303,"下课",1,false)).await.unwrap();
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],false);
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("公告发送失败") && body["ephemeral_message_parameters"]["receiver_user_id"]==1));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}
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
    assert!(tagebot_core::engine::curfew::reconcile(&state,&group,Some(true)).await.unwrap());
    assert_eq!(http.permissions.lock().unwrap()["can_send_messages"],false);
    let mut other_bot=bot.clone();other_bot.id="other-bot".into();other_bot.tg_bot_id+=1;repo.create_bot(&other_bot).await.unwrap();
    let mut other=group.clone();other.id="other-group".into();other.bot_id=other_bot.id.clone();repo.upsert_group(&other).await.unwrap();
    assert!(matches!(tagebot_core::engine::curfew::reconcile(&state,&other,Some(false)).await,Err(AppError::Conflict(_))));
    http.permissions.lock().unwrap()["can_invite_users"]=json!(false);
    assert!(!tagebot_core::engine::curfew::reconcile(&state,&group,Some(false)).await.unwrap());
    let permissions=http.permissions.lock().unwrap().clone();
    assert_eq!(permissions["can_send_messages"],true);assert_eq!(permissions["can_send_photos"],false);assert_eq!(permissions["can_send_videos"],true);assert_eq!(permissions["can_invite_users"],false);
    assert!(tagebot_core::engine::curfew::reconcile(&state,&group,Some(true)).await.unwrap());
    http.permissions.lock().unwrap()["can_send_photos"]=json!(true);
    assert!(matches!(tagebot_core::engine::curfew::reconcile(&state,&group,Some(false)).await,Err(AppError::Conflict(_))));
    assert_eq!(http.permissions.lock().unwrap()["can_send_photos"],true);
    assert_eq!(repo.get_curfew_state(group.tg_chat_id).await.unwrap().unwrap().phase,"on");
    http.permissions.lock().unwrap()["can_send_photos"]=json!(false);
    assert!(!tagebot_core::engine::curfew::reconcile(&state,&group,Some(false)).await.unwrap());
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}
#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_ai_json(&self, _url:&str, _key:&str, body:&Value)->AppResult<Value> {
        self.calls.lock().unwrap().push(("ai".into(),body.clone()));
        Ok(json!({"choices":[{"message":{"content":"根据设定回复"}}]}))
    }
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
            "getChatAdministrators" => Ok(json!({"ok":true,"result":[{"status":"creator","user":{"id":1,"is_bot":false,"first_name":"Group Owner"}}]})),
            "sendMessage" => Ok(json!({"ok":true,"result":{"message_id":123,"date":1,"chat":{"id":body["chat_id"],"type":"private"}}})),
            "answerCallbackQuery" | "setChatTitle" | "setChatDescription" | "deleteMessage" | "banChatMember" | "unbanChatMember" | "restrictChatMember" | "pinChatMessage" => Ok(json!({"ok":true,"result":true})),
            _ => Err(AppError::Telegram(format!("unexpected test method: {method}"))),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected GET".into())) }
}

#[tokio::test]
async fn ai_settings_are_isolated_redacted_and_only_explicit_mentions_trigger_the_provider() {
    use tagebot_core::api::groups::{set_ai_settings,get_ai_settings,get_group,update_group_settings,AiSettingsReq};
    let (state,repo,http,bot,group,path)=fixture().await;
    let make_settings=|endpoint:&str,key:Option<&str>| -> AiSettingsReq {serde_json::from_value(json!({
        "enabled":true,"endpoint":endpoint,"model":"test-model","system_prompt":"只回答汽车问题","api_key":key,"cooldown_seconds":1
    })).unwrap()};
    let _=set_ai_settings(State(state.clone()),auth("owner"),Path(group.id.clone()),Json(make_settings("https://ai.example/v1/chat/completions",Some("very-secret")))).await.unwrap();
    let stored=repo.get_group(&group.id).await.unwrap().unwrap();
    assert!(!stored.settings.ai_reply.api_key_encrypted.contains("very-secret"));
    assert_eq!(tagebot_core::crypto::decrypt_aes_gcm("secret",&stored.settings.ai_reply.api_key_encrypted).unwrap(),"very-secret");
    let public=get_ai_settings(State(state.clone()),auth("owner"),Path(group.id.clone())).await.unwrap().0;
    assert_eq!(public["settings"]["has_api_key"],true);
    assert!(!public.to_string().contains("very-secret"));
    let public_group=get_group(State(state.clone()),auth("owner"),Path(group.id.clone())).await.unwrap().0;
    assert_eq!(public_group["group"]["settings"]["ai_reply"]["api_key_encrypted"],"");
    assert!(set_ai_settings(State(state.clone()),auth("owner"),Path(group.id.clone()),Json(make_settings("https://other.example/v1/chat/completions",None))).await.is_err());
    let mut ordinary=stored.settings.clone();ordinary.ai_reply=Default::default();
    let updated=update_group_settings(State(state.clone()),auth("owner"),Path(group.id.clone()),Json(ordinary)).await.unwrap().0;
    assert_eq!(updated["settings"]["ai_reply"]["api_key_encrypted"],"");
    assert!(repo.get_group(&group.id).await.unwrap().unwrap().settings.ai_reply.enabled);
    let update=|id:i64,text:&str|->Update {serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,"text":text,
        "chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"is_bot":false,"first_name":"User"}}})).unwrap()};
    process_update(&state,&bot,update(801,"普通聊天")).await.unwrap();
    process_update(&state,&bot,update(802,"@TestBot 这是什么车？")).await.unwrap();
    process_update(&state,&bot,update(803,"@TestBot 再问一次")).await.unwrap();
    let reply=|id:i64,text:&str|->Update {serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,"text":text,
        "chat":{"id":-100,"type":"supergroup"},"from":{"id":3,"is_bot":false,"first_name":"User"},
        "reply_to_message":{"message_id":799,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":900,"is_bot":true,"first_name":"Bot"},"text":"Hello"}}})).unwrap()};
    process_update(&state,&bot,reply(804,"@OtherBot hello")).await.unwrap();
    process_update(&state,&bot,reply(805,"汽车保养有什么建议？")).await.unwrap();
    let calls=http.calls.lock().unwrap().clone();
    let ai:Vec<_>=calls.iter().filter(|(method,_)|method=="ai").collect();
    assert_eq!(ai.len(),2);
    assert_eq!(ai[0].1["messages"][0]["content"],"只回答汽车问题");
    assert_eq!(ai[0].1["messages"][1]["content"],"这是什么车？");
    assert_eq!(ai[1].1["messages"][1]["content"],"汽车保养有什么建议？");
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["text"]=="根据设定回复" && body.get("ephemeral_message_parameters").is_none()));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn ai_replies_to_its_own_messages_for_members_and_anonymous_admins() {
    let (state,repo,http,bot,mut group,path)=fixture().await;
    group.id=format!("ai-replies-{}",Uuid::new_v4());group.tg_chat_id=-100999884;
    group.settings.ai_reply=tagebot_core::models::AiReplyConfig{enabled:true,endpoint:"https://ai.example/chat".into(),model:"test".into(),
        system_prompt:"只回答汽车问题".into(),api_key_encrypted:encrypt_aes_gcm("secret","token").unwrap(),cooldown_seconds:60};
    repo.upsert_group(&group).await.unwrap();
    let make=|id:i64,user:i64,sender_chat:Option<i64>,target:i64,username:&str,text:&str| -> Update {
        serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,"message_thread_id":66,"text":text,
            "chat":{"id":group.tg_chat_id,"type":"supergroup"},"from":{"id":user,"is_bot":sender_chat.is_some(),"first_name":"User"},
            "sender_chat":sender_chat.map(|id|json!({"id":id,"type":if id==group.tg_chat_id {"supergroup"}else{"channel"}})),
            "reply_to_message":{"message_id":42,"date":1,"chat":{"id":group.tg_chat_id,"type":"supergroup"},
                "from":{"id":target,"is_bot":true,"username":username,"first_name":"Bot"},"text":"提示"}}})).unwrap()
    };
    process_update(&state,&bot,make(8801,201,None,900,"TestBot","汽车怎么保养？")).await.unwrap();
    process_update(&state,&bot,make(8802,201,None,900,"TestBot","还有什么建议？")).await.unwrap();
    process_update(&state,&bot,make(8803,1087968824,Some(group.tg_chat_id),900,"TestBot","匿名管理员的问题")).await.unwrap();
    process_update(&state,&bot,make(8804,1087968824,Some(-777),900,"TestBot","其他频道不能触发")).await.unwrap();
    process_update(&state,&bot,make(8805,202,None,901,"OtherBot","回复其他机器人")).await.unwrap();
    let mut unsynced=bot.clone();unsynced.tg_bot_id=0;
    process_update(&state,&unsynced,make(8806,203,None,900,"TestBot","旧记录也能识别")).await.unwrap();
    let calls=http.calls.lock().unwrap().clone();
    let questions:Vec<_>=calls.iter().filter(|(method,_)|method=="ai").map(|(_,body)|body["messages"][1]["content"].as_str().unwrap().to_string()).collect();
    assert_eq!(questions,vec!["汽车怎么保养？","匿名管理员的问题","旧记录也能识别"]);
    let answers:Vec<_>=calls.iter().filter(|(method,body)|method=="sendMessage" && body["text"]=="根据设定回复").collect();
    assert_eq!(answers.len(),3);
    assert!(answers.iter().all(|(_,body)|body["chat_id"]==group.tg_chat_id && body["message_thread_id"]==66 && body.get("ephemeral_message_parameters").is_none()));
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("冷却时间")));
    assert!(repo.get_member(&group.id,1087968824).await.unwrap().is_none());
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn ai_connection_test_reports_when_group_feature_is_disabled() {
    use tagebot_core::api::groups::{test_ai_settings,AiTestReq};
    let (state,repo,_http,_bot,mut group,path)=fixture().await;
    group.settings.ai_reply=tagebot_core::models::AiReplyConfig{enabled:false,endpoint:"https://ai.example/chat".into(),model:"test".into(),
        system_prompt:"test".into(),api_key_encrypted:encrypt_aes_gcm("secret","token").unwrap(),cooldown_seconds:10};
    repo.update_group_settings(&group.id,&group.settings).await.unwrap();
    let result=test_ai_settings(State(state.clone()),auth("owner"),Path(group.id.clone()),Json(AiTestReq{question:"测试".into()})).await.unwrap().0;
    assert_eq!(result["answer"],"根据设定回复");assert_eq!(result["enabled"],false);
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn ai_retries_without_reply_when_question_was_deleted() {
    let (mut state,repo,_http,bot,mut group,path)=fixture().await;
    group.id=format!("ai-missing-{}",Uuid::new_v4());group.tg_chat_id=-100999885;
    group.settings.ai_reply=tagebot_core::models::AiReplyConfig{enabled:true,endpoint:"https://ai.example/chat".into(),model:"test".into(),
        system_prompt:"test".into(),api_key_encrypted:encrypt_aes_gcm("secret","token").unwrap(),cooldown_seconds:10};
    repo.upsert_group(&group).await.unwrap();
    let http=Arc::new(AiMissingReplyTelegram::default());state.http=http.clone();
    let update:Update=serde_json::from_value(json!({"update_id":8899,"message":{"message_id":8899,"date":1,"message_thread_id":44,"text":"你好",
        "chat":{"id":group.tg_chat_id,"type":"supergroup"},"from":{"id":301,"first_name":"User"},
        "reply_to_message":{"message_id":7,"date":1,"chat":{"id":group.tg_chat_id,"type":"supergroup"},"from":{"id":900,"is_bot":true,"first_name":"Bot"}}}})).unwrap();
    process_update(&state,&bot,update).await.unwrap();
    let calls=http.calls.lock().unwrap().clone();
    let sent:Vec<_>=calls.iter().filter(|(method,_)|method=="sendMessage").collect();
    assert_eq!(sent.len(),2);assert_eq!(sent[0].1["reply_to_message_id"],8899);
    assert!(sent[1].1.get("reply_to_message_id").is_none());assert_eq!(sent[1].1["message_thread_id"],44);
    assert_eq!(sent[1].1["text"],"AI 结果");
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn group_command_cleanup_waits_30_seconds_and_does_not_delete_other_bots_commands() {
    let (state,repo,http,bot,_group,path)=fixture().await;
    let make=|id:i64,text:&str,message_id:i64| -> Update {
        serde_json::from_value(json!({"update_id":id,"message":{"message_id":message_id,"date":1,"text":text,
            "chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"is_bot":false,"first_name":"User"}}})).unwrap()
    };
    process_update(&state,&bot,make(601,"/top",601)).await.unwrap();
    process_update(&state,&bot,make(602,"/my@TestBot",602)).await.unwrap();
    process_update(&state,&bot,make(603,"/top@OtherBot",603)).await.unwrap();
    process_update(&state,&bot,make(604,"普通聊天",604)).await.unwrap();
    // Temporary-message identifiers can be reused; never queue them for delayed deletion.
    process_update(&state,&bot,make(605,"/top",0)).await.unwrap();
    let jobs=repo.list_due_jobs(chrono::Utc::now().timestamp()+40,50).await.unwrap();
    let jobs:Vec<_>=jobs.into_iter().filter(|job|job.job_type=="delete_command").collect();
    assert_eq!(jobs.len(),2);
    assert!(jobs.iter().all(|job|job.run_at-job.created_at==30));
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)|method=="deleteMessage"));
    for job in &jobs {repo.retry_job(&job.id,chrono::Utc::now().timestamp()-1,"test").await.unwrap();}
    tagebot_core::engine::scheduler::run_due_jobs(&state).await.unwrap();
    let calls=http.calls.lock().unwrap().clone();
    let deleted:Vec<_>=calls.iter().filter(|(method,_)|method=="deleteMessage").map(|(_,body)|body["message_id"].as_i64().unwrap()).collect();
    assert_eq!(deleted.len(),2);
    assert!(deleted.contains(&601) && deleted.contains(&602));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn personal_points_and_rank_queries_are_public_including_ephemeral_command_input() {
    let (state,repo,http,bot,_group,path)=fixture().await;
    for (id,text,message_id) in [(701,"/my@TestBot",701),(702,"/level",702),(703,"/top@TestBot",0),(704,"/rank",704)] {
        let update:Update=serde_json::from_value(json!({"update_id":id,"message":{"message_id":message_id,"date":1,"text":text,
            "ephemeral_message_id":if message_id==0 {Some(33)} else {None},
            "chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"is_bot":false,"first_name":"User"}}})).unwrap();
        process_update(&state,&bot,update).await.unwrap();
    }
    let calls=http.calls.lock().unwrap().clone();
    let replies:Vec<_>=calls.iter().filter(|(method,_)|method=="sendMessage").collect();
    assert_eq!(replies.len(),4);
    assert!(replies.iter().all(|(_,body)|body.get("ephemeral_message_parameters").is_none()));
    assert!(replies.iter().all(|(_,body)|body.get("reply_to_message_id")!=Some(&json!(0))));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

fn auth(id: &str) -> AuthUser {
    AuthUser(JwtClaims{sub:id.into(),username:id.into(),role:"tenant_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)})
}

async fn fixture() -> (AppState, Arc<SqliteStorage>, Arc<FakeTelegram>, BotRecord, GroupRecord, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("tagebot-requested-{}.db", Uuid::new_v4()));
    let repo = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let http = Arc::new(FakeTelegram::default());
    let bot = BotRecord{id:"bot".into(),owner_user_id:"owner".into(),name:"Bot".into(),username:"TestBot".into(),tg_bot_id:900,
        token_encrypted:encrypt_aes_gcm("secret", "token").unwrap(),webhook_secret:"s".into(),webhook_url:String::new(),
        mode:"webhook".into(),is_active:true,last_error:None,created_at:1,updated_at:1};
    repo.create_bot(&bot).await.unwrap();
    let group = GroupRecord{id:"group".into(),bot_id:"bot".into(),tg_chat_id:-100,title:"Group".into(),chat_type:"supergroup".into(),
        is_forum:false,is_active:true,settings:GroupSettings::default(),created_at:1,updated_at:1};
    repo.upsert_group(&group).await.unwrap();
    repo.grant_group_access(&tagebot_core::models::GroupAccessGrant{group_id:group.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let state = AppState{storage:repo.clone(),http:http.clone(),app_secret:"secret".into(),public_url:String::new()};
    (state, repo, http, bot, group, path)
}

#[tokio::test]
async fn administrator_queries_replied_members_points_with_private_feedback() {
    let (state,repo,http,bot,group,path)=fixture().await;
    repo.atomic_adjust_points(&tagebot_core::models::PointsLedger{id:"seed-query".into(),group_id:group.id.clone(),tg_user_id:2,delta:77,balance_after:77,source:"test".into(),remark:String::new(),created_at:1}).await.unwrap();
    let update:Update=serde_json::from_value(json!({"update_id":25,"message":{"message_id":25,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":1,"first_name":"Admin"},"text":"查积分","reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap();
    process_update(&state,&bot,update).await.unwrap();
    let calls=http.calls.lock().unwrap();
    let sent=&calls.iter().find(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("77 分")).unwrap().1;
    assert_eq!(sent["ephemeral_message_parameters"]["receiver_user_id"],1);
    assert!(sent.get("reply_to_message_id").is_none());
    drop(calls);drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn failed_private_and_dm_feedback_falls_back_to_admin_verified_result_button() {
    let (mut state,repo,_http,bot,group,path)=fixture().await;
    let http=Arc::new(FeedbackFailureTelegram::default());state.http=http.clone();
    let update:Update=serde_json::from_value(json!({"update_id":9601,"message":{"message_id":9601,"date":1,"chat":{"id":-100,"type":"supergroup"},
        "from":{"id":1,"first_name":"Admin"},"text":"加积分 5","reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap();
    process_update(&state,&bot,update).await.unwrap();
    assert_eq!(repo.get_member(&group.id,2).await.unwrap().unwrap().points,5);
    let calls=http.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["chat_id"]==1));
    let notice=&calls.iter().find(|(method,body)|method=="sendMessage" && body["chat_id"]==-100 && body.get("reply_markup").is_some()).unwrap().1;
    assert!(!notice["text"].as_str().unwrap().contains("积分"));
    let data=notice["reply_markup"]["inline_keyboard"][0][0]["callback_data"].as_str().unwrap();
    let cb:Update=serde_json::from_value(json!({"update_id":9602,"callback_query":{"id":"fallback","from":{"id":1,"first_name":"Admin"},"data":data,
        "message":{"message_id":789,"date":1,"chat":{"id":-100,"type":"supergroup"}}}})).unwrap();
    process_update(&state,&bot,cb).await.unwrap();
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="answerCallbackQuery" && body["text"].as_str().unwrap_or("").contains("+5")));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn anonymous_points_feedback_is_scheduled_for_deletion_after_thirty_seconds() {
    let (state,repo,http,bot,group,path)=fixture().await;
    let update:Update=serde_json::from_value(json!({"update_id":9851,"message":{"message_id":9851,"date":1,"text":"加积分 5",
        "chat":{"id":-100,"type":"supergroup"},"from":{"id":1087968824,"is_bot":true,"first_name":"GroupAnonymousBot"},
        "sender_chat":{"id":-100,"type":"supergroup"},"reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap();
    process_update(&state,&bot,update).await.unwrap();
    assert_eq!(repo.get_member(&group.id,2).await.unwrap().unwrap().points,5);
    let jobs=repo.list_due_jobs(chrono::Utc::now().timestamp()+40,50).await.unwrap();
    let feedback=jobs.iter().find(|job|job.job_type=="delete_command" && serde_json::from_str::<Value>(&job.payload_json).unwrap()["message_id"]==123).unwrap();
    assert_eq!(feedback.run_at-feedback.created_at,30);
    assert!(!http.calls.lock().unwrap().iter().any(|(method,_)|method=="deleteMessage"));
    repo.retry_job(&feedback.id,chrono::Utc::now().timestamp()-1,"test").await.unwrap();
    tagebot_core::engine::scheduler::run_due_jobs(&state).await.unwrap();
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="deleteMessage" && body["chat_id"]==-100 && body["message_id"]==123));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn temporary_points_feedback_is_not_deleted_using_reusable_ids() {
    let (mut state,repo,_http,bot,_group,path)=fixture().await;
    let http=Arc::new(EphemeralFeedbackTelegram::default());state.http=http.clone();
    let update:Update=serde_json::from_value(json!({"update_id":9852,"message":{"message_id":0,"ephemeral_message_id":7,"date":1,
        "chat":{"id":-100,"type":"supergroup"},"from":{"id":1,"first_name":"Admin"},"text":"/addpoints 5",
        "reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap();
    process_update(&state,&bot,update).await.unwrap();
    let jobs=repo.list_due_jobs(chrono::Utc::now().timestamp()+40,50).await.unwrap();
    assert!(!jobs.iter().any(|job|job.job_type=="delete_command"));
    assert!(http.calls.lock().unwrap().iter().any(|(method,body)|method=="sendMessage" && body["reply_parameters"]["ephemeral_message_id"]==7));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn anonymous_whitelist_and_moderation_publish_results_and_do_not_repeat_actions() {
    let (state,repo,http,bot,mut group,path)=fixture().await;
    group.settings.level_content_permissions.enabled=true;
    repo.update_group_settings(&group.id,&group.settings).await.unwrap();
    let anonymous=|id:i64,text:&str|->Update {serde_json::from_value(json!({"update_id":id,"message":{
        "message_id":id,"date":1,"text":text,"chat":{"id":-100,"type":"supergroup"},
        "from":{"id":1087968824,"is_bot":true,"first_name":"GroupAnonymousBot"},"sender_chat":{"id":-100,"type":"supergroup"},
        "reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap()};
    process_update(&state,&bot,anonymous(9701,"加入白名单")).await.unwrap();
    assert!(repo.has_level_permission_whitelist(&group.id,2).await.unwrap());
    process_update(&state,&bot,anonymous(9702,"/ban")).await.unwrap();
    process_update(&state,&bot,anonymous(9702,"/ban")).await.unwrap();
    process_update(&state,&bot,anonymous(9703,"禁言 10m")).await.unwrap();
    process_update(&state,&bot,anonymous(9703,"禁言 10m")).await.unwrap();
    let foreign:Update=serde_json::from_value(json!({"update_id":9704,"message":{"message_id":9704,"date":1,"text":"/ban","chat":{"id":-100,"type":"supergroup"},
        "from":{"id":1087968824,"is_bot":true,"first_name":"GroupAnonymousBot"},"sender_chat":{"id":-200,"type":"channel"},
        "reply_to_message":{"message_id":8,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":2,"first_name":"Member"}}}})).unwrap();
    process_update(&state,&bot,foreign).await.unwrap();
    let calls=http.calls.lock().unwrap().clone();
    assert_eq!(calls.iter().filter(|(method,_)|method=="banChatMember").count(),1);
    assert_eq!(calls.iter().filter(|(method,_)|method=="restrictChatMember").count(),1);
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("已封禁") && body.get("ephemeral_message_parameters").is_none()));
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("已禁言") && body.get("ephemeral_message_parameters").is_none()));
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("加入等级权限白名单") && body.get("ephemeral_message_parameters").is_none()));
    drop(state);drop(repo);let _=std::fs::remove_file(path);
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
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["reply_parameters"]["ephemeral_message_id"]==7));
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
    process_update(&state, &bot, anonymous(9801,"加积分 7 奖励",-100)).await.unwrap();
    process_update(&state, &bot, anonymous(9801,"加积分 7 奖励",-100)).await.unwrap();
    process_update(&state, &bot, anonymous(9802,"加积分 50",-200)).await.unwrap();
    assert_eq!(repo.get_member(&group.id,2).await.unwrap().unwrap().points,7);
    let ledger = repo.list_points_ledger(&group.id,Some(2),100).await.unwrap();
    assert_eq!(ledger.iter().filter(|l|l.source == "admin_group_adjust").count(),1);
    assert!(ledger.iter().any(|l|l.remark.contains("匿名管理员")));
    let calls=http.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap_or("").contains("+7") && body.get("ephemeral_message_parameters").is_none()));
    process_update(&state, &bot, anonymous(9812,"签到",-100)).await.unwrap();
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
async fn lottery_preview_defaults_to_the_live_group_owner_and_sends_both_previews() {
    let (state, repo, http, _bot, group, path) = fixture().await;
    let request: PreviewLotteryReq = serde_json::from_value(json!({
        "group_id":group.id,"title":"群主预览活动","prize":"礼品",
        "conditions":{"announcement_template":"<b>{title}</b>","draw_announcement_template":"<b>{title}</b> {winnersList}"}
    })).unwrap();
    let Json(result) = preview_lottery(State(state.clone()), auth("owner"), Json(request)).await.unwrap();
    assert_eq!(result["recipient"]["id"], 1);
    assert_eq!(result["recipient"]["name"], "Group Owner");
    let calls = http.calls.lock().unwrap();
    assert_eq!(calls.iter().filter(|(method,_)|method=="getChatAdministrators").count(),1);
    let sends: Vec<_> = calls.iter().filter(|(method,_)|method=="sendMessage").collect();
    assert_eq!(sends.len(),2);
    assert!(sends[0].1["text"].as_str().unwrap().contains("群主预览活动"));
    assert!(sends[1].1["text"].as_str().unwrap().contains("开奖公告预览"));
    assert!(sends.iter().all(|(_,body)|body["chat_id"]==1));
    drop(calls);
    assert!(repo.list_lotteries(Some(&group.id),None).await.unwrap().is_empty());
    drop(state); drop(repo); let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn lottery_publication_uses_selected_group_and_rejects_mismatched_targets() {
    use tagebot_core::engine::lottery::publish_lottery_to_group;
    let (state, repo, http, bot, mut group, path) = fixture().await;
    // The command lock is process-wide; independent SQLite fixtures need
    // different group IDs when cargo runs tests concurrently.
    group.id=format!("publication-{}",Uuid::new_v4()); group.tg_chat_id=-101;
    repo.upsert_group(&group).await.unwrap();
    repo.grant_group_access(&tagebot_core::models::GroupAccessGrant{group_id:group.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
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
    assert_eq!(http.calls.lock().unwrap().iter().filter(|(method,_)|method=="pinChatMessage").count(),1);
    assert_eq!(http.calls.lock().unwrap().iter().find(|(method,_)|method=="pinChatMessage").unwrap().1["chat_id"],group.tg_chat_id);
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
async fn super_admin_can_delete_inactive_lottery_without_changing_points_or_ledger() {
    use tagebot_core::models::{LotteryEntry, ScheduledJob};
    let (state, repo, _http, _bot, group, path) = fixture().await;
    let req: CreateLotteryReq = serde_json::from_value(json!({"group_id":group.id,"title":"删除保护测试","prize":"礼品"})).unwrap();
    let Json(created) = create_lottery(State(state.clone()), auth("owner"), Json(req)).await.unwrap();
    let lottery_id = created["lottery"]["id"].as_str().unwrap().to_string();
    let mut lottery = repo.get_lottery(&lottery_id).await.unwrap().unwrap();
    let root = AuthUser(JwtClaims{sub:"root".into(),username:"root".into(),role:"super_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)});
    assert!(matches!(delete_lottery_record(State(state.clone()),auth("owner"),Path(lottery_id.clone())).await,Err(AppError::Forbidden(_))));
    assert!(matches!(delete_lottery_record(State(state.clone()),root.clone(),Path(lottery_id.clone())).await,Err(AppError::BadRequest(_))));

    repo.atomic_adjust_points(&tagebot_core::models::PointsLedger{id:"lottery-delete-ledger".into(),group_id:group.id.clone(),tg_user_id:77,delta:50,balance_after:50,source:"test_award".into(),remark:"保留流水".into(),created_at:1}).await.unwrap();
    repo.add_lottery_entry(&LotteryEntry{id:"lottery-delete-entry".into(),lottery_id:lottery_id.clone(),tg_user_id:77,username:"member".into(),display_name:"Member".into(),is_winner:false,prize_name:String::new(),redeem_code:String::new(),redeem_status:String::new(),redeemed_by:String::new(),redeemed_at:None,redeem_code_expires_at:None,created_at:1}).await.unwrap();
    let job_id = "lottery-delete-job";
    repo.enqueue_job(&ScheduledJob{id:job_id.into(),job_type:"lottery_draw".into(),payload_json:json!({"lottery_id":lottery_id}).to_string(),run_at:chrono::Utc::now().timestamp()+3600,status:"pending".into(),last_error:None,created_at:1}).await.unwrap();
    lottery.status="cancelled".into();
    repo.update_lottery(&lottery).await.unwrap();

    let _ = delete_lottery_record(State(state.clone()),root,Path(lottery_id.clone())).await.unwrap();
    assert!(repo.get_lottery(&lottery_id).await.unwrap().is_none());
    assert!(repo.list_lottery_entries(&lottery_id).await.unwrap().is_empty());
    assert!(repo.list_lottery_prizes(&lottery_id).await.unwrap().is_empty());
    assert_eq!(repo.get_member(&group.id,77).await.unwrap().unwrap().points,50);
    let ledger=repo.list_points_ledger(&group.id,Some(77),20).await.unwrap();
    assert_eq!(ledger.len(),1);
    assert_eq!(ledger[0].id,"lottery-delete-ledger");
    let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect(&format!("sqlite://{}",path.display())).await.unwrap();
    let pending_jobs:i64=sqlx::query_scalar("SELECT COUNT(*) FROM scheduled_jobs WHERE id=?").bind(job_id).fetch_one(&db).await.unwrap();
    assert_eq!(pending_jobs,0);
    drop(db);drop(state);drop(repo);let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn group_grant_management_requires_super_admin_and_is_scoped() {
    use tagebot_core::models::User;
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
    use tagebot_core::api::{bots::{create_bot, list_bots, CreateBotReq}, middleware::ensure_group_access, users::dashboard_stats};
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
    use tagebot_core::models::{GroupAccessGrant, PointsLedger};
    use tagebot_core::api::middleware::ensure_group_access;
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
    use tagebot_core::api::lotteries::{list_lotteries, LotteryQuery};
    use tagebot_core::models::{GroupAccessGrant, Lottery};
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
    use tagebot_core::api::mall::{use_redemption_code, UseCodeReq};
    use tagebot_core::models::{GroupAccessGrant, MallRedemption};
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
    repo.grant_group_access(&tagebot_core::models::GroupAccessGrant{group_id:channel.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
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
