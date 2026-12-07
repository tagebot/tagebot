//! Report delivery and routing checks use SQLite and an in-memory Telegram fake.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use teleops_core::{crypto::encrypt_aes_gcm, engine::{process_update, pipeline}, error::{AppError, AppResult},
    models::{BotRecord, GroupRecord, GroupSettings}, state::AppState,
    telegram::{Message, Update}, traits::{HttpClient, StorageRepo}};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram { calls:Mutex<Vec<(String,Value)>>, fail_log:AtomicBool, delete_ok:AtomicBool }
#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value> {
        let method=url.rsplit('/').next().unwrap().to_string();
        self.calls.lock().unwrap().push((method.clone(),body.clone()));
        match method.as_str() {
            "sendMessage" if body["chat_id"] == -900 && self.fail_log.load(Ordering::SeqCst) => Err(AppError::Telegram("Forbidden: bot is not a member".into())),
            "sendMessage" => Ok(json!({"ok":true,"result":{"message_id":999,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}})),
            "deleteMessage" => Ok(json!({"ok":true,"result":self.delete_ok.load(Ordering::SeqCst)})),
            "getChatMember" => Ok(json!({"ok":true,"result":{"status":"member","user":{"id":body["user_id"],"first_name":"member"}}})),
            _ => Err(AppError::Telegram(format!("unexpected test method: {method}"))),
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value> { Err(AppError::Telegram("unexpected request".into())) }
}

struct Fixture { state:AppState, bot:BotRecord, group:GroupRecord, http:Arc<FakeTelegram>, db:sqlx::SqlitePool, path:std::path::PathBuf }
impl Fixture {
    async fn new()->Self {
        let path=std::env::temp_dir().join(format!("teleops-reports-{}.sqlite",Uuid::new_v4()));
        let storage=Arc::new(SqliteStorage::connect(&format!("sqlite://{}",path.display())).await.unwrap());
        let db=SqlitePoolOptions::new().max_connections(1).connect_with(SqliteConnectOptions::new().filename(&path)).await.unwrap();
        let http=Arc::new(FakeTelegram::default());
        let secret="fixture-report-key";
        let bot=BotRecord {id:"bot".into(),owner_user_id:"owner".into(),name:"test".into(),username:"MyBot".into(),tg_bot_id:555,
            token_encrypted:encrypt_aes_gcm(secret,"test-token").unwrap(),webhook_secret:"secret".into(),webhook_url:String::new(),
            mode:"webhook".into(),is_active:true,last_error:None,created_at:1,updated_at:1};
        let mut settings=GroupSettings::default(); settings.report.auto_delete_threshold=0;
        let group=GroupRecord {id:"group".into(),bot_id:bot.id.clone(),tg_chat_id:-100123456,title:"<Group>".into(),
            chat_type:"supergroup".into(),is_forum:false,is_active:true,settings,created_at:1,updated_at:1};
        storage.upsert_group(&group).await.unwrap();
        Self {state:AppState {storage,http:http.clone(),app_secret:secret.into(),public_url:String::new()},bot,group,http,db,path}
    }
    fn msg(&self,id:i64,user:i64,text:&str,replied:bool)->Message {
        serde_json::from_value(json!({"message_id":id,"date":1,"text":text,"message_thread_id":42,
            "from":{"id":user,"first_name":"reporter<&>"},"chat":{"id":self.group.tg_chat_id,"type":"supergroup","title":"<Group>"},
            "reply_to_message":if replied {Some(json!({"message_id":77,"date":1,"text":"<unsafe>& ad", "from":{"id":99,"first_name":"target"},"chat":{"id":self.group.tg_chat_id,"type":"supergroup"}}))}else{None}
        })).unwrap()
    }
    async fn send(&self,id:i64,user:i64,text:&str,replied:bool) {
        process_update(&self.state,&self.bot,serde_json::from_value::<Update>(json!({"update_id":id,"message":self.msg(id,user,text,replied)})).unwrap()).await.unwrap();
    }
    async fn count(&self)->i64 { sqlx::query_scalar("SELECT COUNT(*) FROM report_logs").fetch_one(&self.db).await.unwrap() }
    fn texts(&self)->Vec<String> { self.http.calls.lock().unwrap().iter().filter(|(m,_)|m=="sendMessage").map(|(_,b)|b["text"].as_str().unwrap().to_string()).collect() }
    async fn clean(self) { self.db.close().await; let path=self.path.clone(); drop(self); let _=std::fs::remove_file(path); }
}

#[tokio::test]
async fn reports_route_custom_commands_and_escape_content_with_unique_reporter_count() {
    let mut f=Fixture::new().await;
    f.send(1,10,"举报",true).await;
    f.send(2,11,"举报 广告<链接>",true).await;
    f.group.settings.report.command="反馈".into();
    f.state.storage.update_group_settings(&f.group.id,&f.group.settings).await.unwrap();
    f.send(3,12,"反馈 垃圾内容",true).await;
    f.send(4,13,"/report@MyBot 其他原因",true).await;
    f.send(5,10,"反馈 重复举报",true).await;
    assert_eq!(f.count().await,4);
    let texts=f.texts();
    assert!(texts.iter().any(|t|t.contains("理由：未填写")));
    assert!(texts.iter().any(|t|t.contains("广告&lt;链接&gt;")));
    assert!(texts.iter().all(|t|t.contains("&lt;unsafe&gt;&amp; ad") && t.contains("https://t.me/c/123456/77")));
    assert!(texts.last().unwrap().contains("累计举报人数：4"));
    let calls=f.http.calls.lock().unwrap().len();
    f.send(6,14,"/report@OtherBot 不应处理",true).await;
    assert_eq!(f.count().await,4);
    assert_eq!(f.http.calls.lock().unwrap().len(),calls);
    f.clean().await;
}

#[tokio::test]
async fn report_help_disabled_and_cross_chat_requests_never_create_reports() {
    let mut f=Fixture::new().await;
    f.send(1,10,"举报",false).await;
    assert!(f.texts().last().unwrap().contains("请回复需要举报"));
    let mut message=f.msg(2,10,"举报",true);
    message.reply_to_message.as_mut().unwrap().chat.id=-100999;
    let sender=message.from.clone().unwrap();
    assert!(pipeline::handle_report_command(&f.state,&f.group,&f.state.tg_client(&f.bot).unwrap(),&message,&sender,"").await.is_err());
    f.group.settings.report.enabled=false;
    f.state.storage.update_group_settings(&f.group.id,&f.group.settings).await.unwrap();
    f.send(3,10,"举报",true).await;
    assert!(f.texts().last().unwrap().contains("尚未开启举报"));
    assert_eq!(f.count().await,0);
    f.clean().await;
}

#[tokio::test]
async fn failed_notification_and_false_delete_are_never_reported_as_success() {
    let mut f=Fixture::new().await;
    f.group.settings.report.admin_log_chat_id=Some(-900);
    f.group.settings.report.auto_delete_threshold=1;
    f.state.storage.update_group_settings(&f.group.id,&f.group.settings).await.unwrap();
    f.http.fail_log.store(true,Ordering::SeqCst);
    f.send(1,10,"举报 原因",true).await;
    let texts=f.texts();
    let note=texts.last().unwrap();
    assert!(note.contains("举报已记录，但通知发送失败"));
    assert!(note.contains("删除消息未成功"));
    assert!(!note.contains("原消息已删除"));
    assert_eq!(f.count().await,1);
    let calls=f.http.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|(m,b)|m=="sendMessage" && b["chat_id"] == -900 && b.get("reply_to_message_id").is_none() && b.get("message_thread_id").is_none()));
    f.http.fail_log.store(false,Ordering::SeqCst); f.http.delete_ok.store(true,Ordering::SeqCst);
    f.send(2,11,"举报",true).await;
    assert!(f.texts().last().unwrap().contains("原消息已删除"));
    assert_eq!(f.count().await,2);
    f.clean().await;
}
