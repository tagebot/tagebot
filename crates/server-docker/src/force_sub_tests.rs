//! Subscription checks distinguish an actual absence from API/permission failures.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::{Arc, Mutex}};
use tagebot_core::{api::{groups::{check_force_sub_target, update_group_settings, ForceSubCheckReq}, middleware::AuthUser},
    crypto::{encrypt_aes_gcm, JwtClaims}, engine::{lottery, pipeline}, error::{AppError, AppResult},
    models::*, state::AppState, telegram::Message, traits::{HttpClient, StorageRepo}};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram { calls: Mutex<Vec<(String, Value)>>, roles: Mutex<HashMap<(i64, i64), Value>> }
impl FakeTelegram {
    fn role(&self, chat: i64, user: i64, status: &str, is_member: Option<bool>) {
        self.roles.lock().unwrap().insert((chat,user), json!({"status":status,"is_member":is_member,"user":{"id":user,"first_name":"User"}}));
    }
    fn clear_calls(&self) { self.calls.lock().unwrap().clear(); }
    fn calls(&self) -> Vec<(String,Value)> { self.calls.lock().unwrap().clone() }
}
#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value> {
        let method=url.rsplit('/').next().unwrap().to_string();
        self.calls.lock().unwrap().push((method.clone(),body.clone()));
        match method.as_str() {
            "getChatMember" => {
                let key=(body["chat_id"].as_i64().unwrap(),body["user_id"].as_i64().unwrap());
                self.roles.lock().unwrap().get(&key).cloned().map(|result|json!({"ok":true,"result":result}))
                    .ok_or_else(||AppError::Telegram("unavailable".into()))
            },
            "sendMessage" => Ok(json!({"ok":true,"result":{"message_id":999,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}})),
            "deleteMessage" => Ok(json!({"ok":true,"result":true})),
            _ => Err(AppError::Telegram(format!("unexpected method {method}"))),
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value> { Err(AppError::Telegram("unexpected GET".into())) }
}
struct Fixture { state: AppState, bot: BotRecord, group: GroupRecord, http: Arc<FakeTelegram>, path: std::path::PathBuf }
impl Fixture {
    async fn new()->Self {
        let path=std::env::temp_dir().join(format!("tagebot-sub-{}.sqlite",Uuid::new_v4()));
        let storage=Arc::new(SqliteStorage::connect(&format!("sqlite://{}",path.display())).await.unwrap());
        let http=Arc::new(FakeTelegram::default());
        let bot=BotRecord{id:"bot".into(),owner_user_id:"owner".into(),name:"Test".into(),username:"TestBot".into(),tg_bot_id:555,
            token_encrypted:encrypt_aes_gcm("secret","token").unwrap(),webhook_secret:"s".into(),webhook_url:String::new(),mode:"webhook".into(),
            is_active:true,last_error:None,created_at:1,updated_at:1};
        storage.create_bot(&bot).await.unwrap();
        let mut settings=GroupSettings::default();
        settings.force_sub.enabled=true; settings.force_sub.prompt_delete_secs=0;
        settings.force_sub.required_chats=vec![RequiredChat{chat_id:-100200,title:"频道<&>".into(),invite_link:"https://t.me/example".into()}];
        let group=GroupRecord{id:"group".into(),bot_id:bot.id.clone(),tg_chat_id:-100100,title:"Group".into(),chat_type:"supergroup".into(),
            is_forum:false,is_active:true,settings,created_at:1,updated_at:1};
        storage.upsert_group(&group).await.unwrap();
        storage.grant_group_access(&tagebot_core::models::GroupAccessGrant{group_id:group.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
        storage.atomic_adjust_points(&PointsLedger{id:"seed".into(),group_id:group.id.clone(),tg_user_id:42,delta:10,balance_after:0,
            source:"test".into(),remark:String::new(),created_at:1}).await.unwrap();
        http.role(-100100,42,"member",None);
        Self{state:AppState{storage,http:http.clone(),app_secret:"secret".into(),public_url:String::new()},bot,group,http,path}
    }
    fn message(&self)->Message { serde_json::from_value(json!({"message_id":12,"date":1,"text":"hello","message_thread_id":7,
        "from":{"id":42,"first_name":"User"},"chat":{"id":-100100,"type":"supergroup"}})).unwrap() }
    async fn run(&self)->bool {
        let msg=self.message(); let member=self.state.storage.get_member("group",42).await.unwrap().unwrap();
        pipeline::run_force_sub_middleware(&self.state,&self.bot,&self.group,&self.state.tg_client(&self.bot).unwrap(),&msg,msg.from.as_ref().unwrap(),&member).await.unwrap()
    }
    fn clean(self) { let path=self.path.clone(); drop(self); let _=std::fs::remove_file(path); }
}
fn owner(id:&str)->AuthUser { AuthUser(JwtClaims{sub:id.into(),username:id.into(),role:"tenant_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)}) }

#[tokio::test]
async fn confirmed_members_are_not_blocked_and_restricted_absence_requires_bot_admin() {
    let f=Fixture::new().await;
    for (role,flag) in [("creator",None),("administrator",None),("member",None),("restricted",Some(true))] {
        f.http.role(-100200,42,role,flag); f.http.clear_calls();
        assert!(!f.run().await,"{role}");
        assert!(f.http.calls().iter().all(|(m,_)|m!="deleteMessage" && m!="sendMessage"));
    }
    f.http.role(-100200,555,"administrator",None);
    for (role,flag) in [("left",None),("kicked",None),("restricted",Some(false))] {
        f.http.role(-100200,42,role,flag); f.http.clear_calls();
        assert!(f.run().await,"{role}");
        let calls=f.http.calls();
        assert!(calls.iter().any(|(m,_)|m=="deleteMessage"));
        assert!(calls.iter().any(|(m,b)|m=="sendMessage" && b["text"].as_str().unwrap().contains("频道&lt;&amp;&gt;")));
    }
    f.clean();
}

#[tokio::test]
async fn failures_and_missing_bot_rights_never_accuse_or_delete() {
    let mut f=Fixture::new().await;
    // Missing target response, a restricted response without is_member, and a
    // negative response without target-chat administrator status are unknown.
    for mode in 0..3 {
        if mode==1 { f.http.role(-100200,42,"restricted",None); }
        if mode==2 { f.http.role(-100200,42,"left",None); f.http.role(-100200,555,"member",None); }
        f.http.clear_calls(); assert!(f.run().await);
        let calls=f.http.calls();
        assert!(calls.iter().all(|(m,_)|m!="deleteMessage"));
        assert!(calls.iter().any(|(m,b)|m=="sendMessage" && b["text"].as_str().unwrap().contains("暂时无法核验") && b["reply_to_message_id"]==12));
        assert!(calls.iter().filter(|(m,_)|m=="sendMessage").all(|(_,b)|!b["text"].as_str().unwrap().contains("请先关注/加入")));
    }
    // Even another confirmed missing target must not turn a mixed unknown
    // result into a potentially misleading deletion or accusation.
    f.group.settings.force_sub.required_chats.push(RequiredChat{chat_id:-100300,title:"Other".into(),invite_link:String::new()});
    f.http.role(-100300,42,"left",None); f.http.role(-100300,555,"administrator",None);
    f.http.clear_calls(); assert!(f.run().await);
    assert!(f.http.calls().iter().all(|(method,_)|method!="deleteMessage"));
    f.clean();
}

#[tokio::test]
async fn diagnostic_is_scoped_and_settings_require_valid_distinct_target_ids() {
    let f=Fixture::new().await;
    assert!(matches!(check_force_sub_target(State(f.state.clone()),owner("other"),Path("group".into()),Json(ForceSubCheckReq{chat_id:-100200})).await,Err(AppError::Forbidden(_))));
    for (role,expected) in [("administrator","ready"),("member","not_admin")] {
        f.http.role(-100200,555,role,None);
        let Json(data)=check_force_sub_target(State(f.state.clone()),owner("owner"),Path("group".into()),Json(ForceSubCheckReq{chat_id:-100200})).await.unwrap();
        assert_eq!(data["status"],expected);
    }
    let Json(data)=check_force_sub_target(State(f.state.clone()),owner("owner"),Path("group".into()),Json(ForceSubCheckReq{chat_id:-100999})).await.unwrap();
    assert_eq!(data["status"],"unavailable");
    for ids in [vec![],vec![0],vec![123],vec![-100200,-100200]] {
        let mut settings=f.group.settings.clone();
        settings.force_sub.required_chats=ids.into_iter().map(|id|RequiredChat{chat_id:id,title:String::new(),invite_link:String::new()}).collect();
        assert!(update_group_settings(State(f.state.clone()),owner("owner"),Path("group".into()),Json(settings)).await.is_err());
    }
    f.clean();
}

#[tokio::test]
async fn draw_does_not_disqualify_people_on_unavailable_membership_checks() {
    let f=Fixture::new().await;
    let mut conditions=LotteryConditions::default(); conditions.recheck_on_draw=true; conditions.join_command="报名".into();
    conditions.required_chats=f.group.settings.force_sub.required_chats.clone();
    let l=Lottery{id:"lottery".into(),bot_id:f.bot.id.clone(),group_id:f.group.id.clone(),tg_chat_id:f.group.tg_chat_id,tg_message_id:0,
        title:"Test".into(),description:String::new(),prize:"Prize".into(),winner_count:1,cost_points:3,min_points:0,draw_type:"manual".into(),
        draw_at:None,max_participants:None,conditions,prizes:vec![],status:"active".into(),created_by:"owner".into(),created_at:1,drawn_at:None,participant_count:0};
    f.state.storage.create_lottery(&l).await.unwrap();
    let mut msg=f.message(); msg.text=Some("报名".into());
    assert!(lottery::handle_join_command(&f.state,&f.bot,&f.group,&f.state.tg_client(&f.bot).unwrap(),&msg,msg.from.as_ref().unwrap()).await.unwrap());
    assert!(f.state.storage.list_lottery_entries(&l.id).await.unwrap().is_empty());
    assert_eq!(f.state.storage.get_member("group",42).await.unwrap().unwrap().points,10);
    assert!(f.http.calls().iter().any(|(method,body)|method=="sendMessage" && body["text"].as_str().unwrap().contains("暂时无法核验")));
    let e=LotteryEntry{id:"entry".into(),lottery_id:l.id.clone(),tg_user_id:42,username:String::new(),display_name:"User".into(),
        is_winner:false,prize_name:String::new(),redeem_code:String::new(),redeem_status:String::new(),redeemed_by:String::new(),redeemed_at:None,redeem_code_expires_at:None,created_at:1};
    f.state.storage.add_lottery_entry(&e).await.unwrap();
    assert!(lottery::draw_lottery(&f.state,&l.id).await.is_err());
    assert_eq!(f.state.storage.get_lottery(&l.id).await.unwrap().unwrap().status,"active");
    assert!(!f.state.storage.list_lottery_entries(&l.id).await.unwrap()[0].is_winner);
    f.clean();
}
