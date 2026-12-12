//! Enrollment must never commit an entry without its debit and ledger entry.
use crate::{storage_postgres::PostgresStorage, storage_sqlite::SqliteStorage};
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use tagebot_core::{api::{lotteries::{update_join_command, JoinCommandReq}, middleware::AuthUser},
    crypto::{encrypt_aes_gcm, JwtClaims}, engine::{lottery, process_update},
    error::{AppError, AppResult}, models::*, state::AppState, telegram::{Message, Update}, traits::{HttpClient, StorageRepo}};
use tokio::task::JoinSet;
use uuid::Uuid;

fn test_postgres_url() -> String {
    std::env::var("TAGEBOT_TEST_POSTGRES_URL")
        .or_else(|_| std::env::var("TELEOPS_TEST_POSTGRES_URL"))
        .expect("TAGEBOT_TEST_POSTGRES_URL must point to a disposable test database")
}

fn activity(id: &str, group: &str, cost: i64) -> Lottery {
    Lottery {id:id.into(),bot_id:"bot".into(),group_id:group.into(),tg_chat_id:-100123,tg_message_id:0,
        title:"Test activity".into(),description:String::new(),prize:"Prize".into(),winner_count:1,cost_points:cost,min_points:0,
        draw_type:"manual".into(),draw_at:None,max_participants:None,conditions:LotteryConditions::default(),prizes:vec![],
        status:"active".into(),created_by:"owner".into(),created_at:1,drawn_at:None,participant_count:0}
}
fn entry(id: &str, user: i64) -> LotteryEntry {
    LotteryEntry {id:Uuid::new_v4().to_string(),lottery_id:id.into(),tg_user_id:user,username:format!("user{user}"),display_name:"Member".into(),
        is_winner:false,prize_name:String::new(),redeem_code:String::new(),redeem_status:String::new(),redeemed_by:String::new(),redeemed_at:None,redeem_code_expires_at:None,created_at:1}
}
async fn seed(repo: &dyn StorageRepo, group: &str, user: i64, amount: i64) {
    repo.atomic_adjust_points(&PointsLedger {id:Uuid::new_v4().to_string(),group_id:group.into(),tg_user_id:user,delta:amount,
        balance_after:0,source:"test".into(),remark:String::new(),created_at:1}).await.unwrap();
}

async fn atomic_enrollment_suite(repo: Arc<dyn StorageRepo>) -> String {
    let group=Uuid::new_v4().to_string();
    // Storage enforces uniqueness even when two API workers validate at once.
    let mut first=activity(&Uuid::new_v4().to_string(),&group,0);
    let mut second=activity(&Uuid::new_v4().to_string(),&group,0);
    first.conditions.join_command="/race".into(); second.conditions.join_command="/race".into();
    let (a,b)=tokio::join!(repo.create_lottery(&first),repo.create_lottery(&second));
    assert_eq!([a,b].iter().filter(|r|r.is_ok()).count(),1);
    let x=activity(&Uuid::new_v4().to_string(),&group,0);
    let y=activity(&Uuid::new_v4().to_string(),&group,0);
    repo.create_lottery(&x).await.unwrap(); repo.create_lottery(&y).await.unwrap();
    let (a,b)=tokio::join!(repo.set_lottery_join_command(&x.id,"同时报名"),repo.set_lottery_join_command(&y.id,"同时报名"));
    assert_eq!([a,b].iter().filter(|r|matches!(r,Ok(true))).count(),1);
    for user in 42..=45 { seed(&*repo,&group,user,10).await; }
    let a=activity(&Uuid::new_v4().to_string(),&group,6);
    repo.create_lottery(&a).await.unwrap();
    let mut tasks=JoinSet::new();
    for _ in 0..12 { let repo=repo.clone(); let e=entry(&a.id,42); tasks.spawn(async move {repo.atomic_join_lottery(&e,0).await}); }
    let mut inserted=0;
    while let Some(result)=tasks.join_next().await { inserted+=usize::from(result.unwrap().unwrap()); }
    assert_eq!(inserted,1);
    assert_eq!(repo.get_member(&group,42).await.unwrap().unwrap().points,4);
    assert_eq!(repo.list_lottery_entries(&a.id).await.unwrap().len(),1);
    let ledger=repo.list_points_ledger(&group,Some(42),100).await.unwrap();
    assert_eq!(ledger.iter().filter(|e|e.source=="lottery_cost").count(),1);
    assert_eq!(ledger.iter().find(|e|e.source=="lottery_cost").unwrap().balance_after,4);
    let b=activity(&Uuid::new_v4().to_string(),&group,6);
    repo.create_lottery(&b).await.unwrap();
    assert!(repo.atomic_join_lottery(&entry(&b.id,42),0).await.is_err());
    assert!(repo.list_lottery_entries(&b.id).await.unwrap().is_empty());
    let c=activity(&Uuid::new_v4().to_string(),&group,3);
    let d=activity(&Uuid::new_v4().to_string(),&group,3);
    repo.create_lottery(&c).await.unwrap(); repo.create_lottery(&d).await.unwrap();
    let ce=entry(&c.id,42); let de=entry(&d.id,42);
    let (cr,dr)=tokio::join!(repo.atomic_join_lottery(&ce,0),repo.atomic_join_lottery(&de,0));
    assert_eq!([cr,dr].into_iter().filter(|r|matches!(r,Ok(true))).count(),1);
    assert_eq!(repo.get_member(&group,42).await.unwrap().unwrap().points,1);

    let mut limited=activity(&Uuid::new_v4().to_string(),&group,6); limited.max_participants=Some(1);
    repo.create_lottery(&limited).await.unwrap();
    let e43=entry(&limited.id,43); let e44=entry(&limited.id,44);
    let (r43,r44)=tokio::join!(repo.atomic_join_lottery(&e43,0),repo.atomic_join_lottery(&e44,0));
    assert_eq!([r43,r44].into_iter().filter(|r|matches!(r,Ok(true))).count(),1);
    assert_eq!(repo.list_lottery_entries(&limited.id).await.unwrap().len(),1);
    assert_eq!(repo.get_member(&group,43).await.unwrap().unwrap().points+repo.get_member(&group,44).await.unwrap().unwrap().points,14);

    let mut expired=activity(&Uuid::new_v4().to_string(),&group,2); expired.draw_type="time".into(); expired.draw_at=Some(1);
    repo.create_lottery(&expired).await.unwrap();
    assert!(repo.atomic_join_lottery(&entry(&expired.id,45),0).await.is_err());
    assert!(repo.list_lottery_entries(&expired.id).await.unwrap().is_empty());
    let failed=activity(&Uuid::new_v4().to_string(),&group,2); repo.create_lottery(&failed).await.unwrap();
    // An injected final-ledger unique conflict must roll back BOTH entry and debit.
    repo.atomic_adjust_points(&PointsLedger {id:format!("lottery-join:{}:45",failed.id),group_id:group.clone(),tg_user_id:45,
        delta:0,balance_after:0,source:"injected_conflict".into(),remark:String::new(),created_at:1}).await.unwrap();
    assert!(repo.atomic_join_lottery(&entry(&failed.id,45),0).await.is_err());
    assert_eq!(repo.get_member(&group,45).await.unwrap().unwrap().points,10);
    assert!(repo.list_lottery_entries(&failed.id).await.unwrap().is_empty());
    group
}

#[tokio::test]
async fn sqlite_lottery_join_is_atomic_idempotent_capped_and_rolls_back() {
    let path=std::env::temp_dir().join(format!("tagebot-lottery-{}.db",Uuid::new_v4()));
    let repo=Arc::new(SqliteStorage::connect(&format!("sqlite://{}",path.display())).await.unwrap());
    atomic_enrollment_suite(repo.clone()).await;
    drop(repo); let _=std::fs::remove_file(path);
}

#[tokio::test]
#[ignore="requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn postgres_lottery_join_is_atomic_idempotent_capped_and_rolls_back() {
    let url=test_postgres_url();
    let repo=Arc::new(PostgresStorage::connect(&url).await.unwrap());
    let group=atomic_enrollment_suite(repo).await;
    let pool=sqlx::PgPool::connect(&url).await.unwrap();
    sqlx::query("DELETE FROM lottery_entries WHERE lottery_id IN (SELECT id FROM lotteries WHERE group_id=$1)").bind(&group).execute(&pool).await.unwrap();
    for table in ["lotteries","points_ledger","group_members"] {sqlx::query(&format!("DELETE FROM {table} WHERE group_id=$1")).bind(&group).execute(&pool).await.unwrap();}
    pool.close().await;
}

#[derive(Default)]
struct FakeTelegram { calls:Mutex<Vec<(String,Value)>>, fail_edit:AtomicBool,
    pause_member:AtomicBool, entered:tokio::sync::Notify, resume:tokio::sync::Notify }
#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self,url:&str,body:&Value)->AppResult<Value> {
        let method=url.rsplit('/').next().unwrap(); self.calls.lock().unwrap().push((method.into(),body.clone()));
        if method=="getChatMember" && self.pause_member.swap(false,Ordering::SeqCst) {
            self.entered.notify_one(); self.resume.notified().await;
        }
        if method=="editMessageText" && self.fail_edit.load(Ordering::SeqCst) {return Err(AppError::Telegram("edit denied".into()));}
        match method {
            "sendMessage"|"editMessageText"=>Ok(json!({"ok":true,"result":{"message_id":99,"date":1,"chat":{"id":body["chat_id"],"type":"supergroup"}}})),
            "answerCallbackQuery"=>Ok(json!({"ok":true,"result":true})),
            "getChatMember"=>Ok(json!({"ok":true,"result":{"status":"member","user":{"id":body["user_id"],"is_bot":false,"first_name":"Member"}}})),
            _=>Err(AppError::Telegram(format!("unexpected {method}")))
        }
    }
    async fn get_json(&self,_:&str)->AppResult<Value> {Err(AppError::Telegram("unexpected GET".into()))}
}
fn message(text:&str,id:i64)->Message {
    serde_json::from_value(json!({"message_id":id,"message_thread_id":7,"date":1,"text":text,
        "from":{"id":42,"is_bot":false,"first_name":"Member"},"chat":{"id":-100123,"type":"supergroup"}})).unwrap()
}
fn owner(id:&str)->AuthUser {AuthUser(JwtClaims {sub:id.into(),username:id.into(),role:"tenant_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)})}

#[tokio::test]
async fn custom_command_routes_exactly_replies_to_sender_and_protects_configuration() {
    let path=std::env::temp_dir().join(format!("tagebot-lottery-command-{}.db",Uuid::new_v4()));
    let repo=Arc::new(SqliteStorage::connect(&format!("sqlite://{}",path.display())).await.unwrap());
    let http=Arc::new(FakeTelegram::default());
    let state=AppState {storage:repo.clone(),http:http.clone(),app_secret:"secret".into(),public_url:String::new()};
    let bot=BotRecord {id:"bot".into(),owner_user_id:"owner".into(),name:"Bot".into(),username:"MyBot".into(),tg_bot_id:900,
        token_encrypted:encrypt_aes_gcm("secret","token").unwrap(),webhook_secret:"s".into(),webhook_url:String::new(),mode:"polling".into(),is_active:true,last_error:None,created_at:1,updated_at:1};
    repo.create_bot(&bot).await.unwrap();
    let group=GroupRecord {id:"group".into(),bot_id:bot.id.clone(),tg_chat_id:-100123,title:"Group".into(),chat_type:"supergroup".into(),
        is_forum:true,is_active:true,settings:GroupSettings::default(),created_at:1,updated_at:1};
    repo.upsert_group(&group).await.unwrap(); seed(&*repo,"group",42,10).await;
    repo.grant_group_access(&tagebot_core::models::GroupAccessGrant{group_id:group.id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let mut active=activity("activity","group",6); active.conditions.join_command="/join".into(); active.tg_message_id=99;
    repo.create_lottery(&active).await.unwrap(); let tg=state.tg_client(&bot).unwrap();
    for text in ["/join@OtherBot","/join extra","prefix /join","@OtherBot /join","@MyBot /join extra"] {
        let msg=message(text,1); assert!(!lottery::handle_join_command(&state,&bot,&group,&tg,&msg,msg.from.as_ref().unwrap()).await.unwrap());
    }
    assert!(http.calls.lock().unwrap().is_empty());
    let msg=message("/JOIN@mybot",2);
    let update:Update=serde_json::from_value(json!({"update_id":2,"message":msg})).unwrap();
    process_update(&state,&bot,update).await.unwrap();
    assert_eq!(repo.get_member("group",42).await.unwrap().unwrap().points,4);
    assert_eq!(repo.list_lottery_entries("activity").await.unwrap().len(),1);
    let calls=http.calls.lock().unwrap().clone();
    assert!(calls.iter().all(|(method,_)|method!="answerCallbackQuery"));
    let reply=&calls.iter().find(|(method,_)|method=="sendMessage").unwrap().1;
    assert!(reply.get("reply_to_message_id").is_none()); assert_eq!(reply["ephemeral_message_parameters"]["receiver_user_id"],42); assert_eq!(reply["message_thread_id"],7);
    assert!(calls.iter().any(|(method,body)|method=="editMessageText" && body["text"].as_str().unwrap().contains("消耗 6 积分")));
    let msg=message("@MyBot /join",3); lottery::handle_join_command(&state,&bot,&group,&tg,&msg,msg.from.as_ref().unwrap()).await.unwrap();
    assert_eq!(repo.get_member("group",42).await.unwrap().unwrap().points,4);
    assert!(http.calls.lock().unwrap().last().unwrap().1["text"].as_str().unwrap().contains("已经"));

    let bad=update_join_command(State(state.clone()),owner("other"),Path(active.id.clone()),Json(JoinCommandReq{join_command:"新口令".into()})).await;
    assert!(matches!(bad,Err(AppError::Forbidden(_))));
    for reserved in ["/checkin","签到","签到排行","举报","ban","BAN","加分"] {
        assert!(lottery::validate_join_command(&state,&group,reserved,None).await.is_err(),"{reserved}");
    }
    assert!(lottery::validate_join_command(&state,&group,"/JOIN",None).await.is_err());
    let Json(saved)=update_join_command(State(state.clone()),owner("owner"),Path(active.id.clone()),Json(JoinCommandReq{join_command:" 幸运报名 ".into()})).await.unwrap();
    assert_eq!(saved["join_command"],"幸运报名");
    assert!(saved["warning"].is_null());
    let stored=repo.get_lottery(&active.id).await.unwrap().unwrap();
    assert_eq!(stored.cost_points,6); assert_eq!(stored.conditions.join_command,"幸运报名");
    for field in 0..5 {
        let mut settings=group.settings.clone();
        match field {0=>settings.checkin_keyword="幸运报名".into(),1=>settings.checkin_rank_command="幸运报名".into(),
            2=>settings.checkin_calendar_command="幸运报名".into(),3=>settings.lottery.query_command="幸运报名".into(),_=>settings.report.command="幸运报名".into()};
        assert!(tagebot_core::api::groups::update_group_settings(State(state.clone()),owner("owner"),Path("group".into()),Json(settings)).await.is_err());
    }
    // Simulate a legacy database containing duplicate commands; fail safely.
    let mut duplicate=activity("duplicate","group",2); repo.create_lottery(&duplicate).await.unwrap();
    let db=sqlx::SqlitePool::connect(&format!("sqlite://{}",path.display())).await.unwrap();
    sqlx::query("UPDATE lotteries SET conditions_json=json_set(conditions_json,'$.join_command','幸运报名') WHERE id='duplicate'").execute(&db).await.unwrap();
    db.close().await; duplicate.conditions.join_command="幸运报名".into();
    let msg=message("幸运报名",4); lottery::handle_join_command(&state,&bot,&group,&tg,&msg,msg.from.as_ref().unwrap()).await.unwrap();
    assert!(repo.list_lottery_entries(&duplicate.id).await.unwrap().is_empty());
    assert_eq!(repo.get_member("group",42).await.unwrap().unwrap().points,4);
    assert!(http.calls.lock().unwrap().last().unwrap().1["text"].as_str().unwrap().contains("没有报名或扣分"));
    http.fail_edit.store(true,Ordering::SeqCst);
    let Json(saved)=update_join_command(State(state.clone()),owner("owner"),Path(active.id.clone()),Json(JoinCommandReq{join_command:String::new()})).await.unwrap();
    assert!(saved["warning"].is_string());
    assert!(repo.get_lottery(&active.id).await.unwrap().unwrap().conditions.join_command.is_empty());
    duplicate.status="drawn".into(); repo.update_lottery(&duplicate).await.unwrap();
    assert!(update_join_command(State(state.clone()),owner("owner"),Path(duplicate.id.clone()),Json(JoinCommandReq{join_command:"新口令".into()})).await.is_err());
    let mut expired=activity("expired","group",2); expired.conditions.join_command="过期".into(); expired.draw_at=Some(1); repo.create_lottery(&expired).await.unwrap();
    let msg=message("过期",5); lottery::handle_join_command(&state,&bot,&group,&tg,&msg,msg.from.as_ref().unwrap()).await.unwrap();
    assert!(repo.list_lottery_entries(&expired.id).await.unwrap().is_empty());
    assert_eq!(repo.get_member("group",42).await.unwrap().unwrap().points,4);

    // A continuous-speech condition checks recorded consecutive days, not
    // the unrelated lifetime message count; failed attempts never debit.
    let mut streak_lottery=activity("streak","group",3);
    streak_lottery.conditions.join_command="连续报名".into();
    streak_lottery.conditions.min_continuous_speech=3;
    repo.create_lottery(&streak_lottery).await.unwrap(); seed(&*repo,"group",49,10).await;
    let mut streak_msg=message("连续报名",50); streak_msg.from.as_mut().unwrap().id=49;
    lottery::handle_join_command(&state,&bot,&group,&tg,&streak_msg,streak_msg.from.as_ref().unwrap()).await.unwrap();
    assert_eq!(repo.get_member("group",49).await.unwrap().unwrap().points,10);
    assert!(repo.list_lottery_entries("streak").await.unwrap().is_empty());
    let (today,_)=tagebot_core::engine::points::group_today_date(group.settings.timezone_offset_hours);
    repo.upsert_user_streak(&UserStreak{group_id:"group".into(),tg_user_id:49,current_streak:3,max_streak:3,last_active_date:today,updated_at:1}).await.unwrap();
    lottery::handle_join_command(&state,&bot,&group,&tg,&streak_msg,streak_msg.from.as_ref().unwrap()).await.unwrap();
    assert_eq!(repo.get_member("group",49).await.unwrap().unwrap().points,7);
    assert_eq!(repo.list_lottery_entries("streak").await.unwrap().len(),1);

    // A paused draw has already snapshotted participants. Concurrent enrollment
    // and cancellation must not add a paid entry outside that snapshot.
    let mut drawing=activity("drawing","group",2); drawing.conditions.join_command="开奖中".into();
    drawing.conditions.recheck_on_draw=true; repo.create_lottery(&drawing).await.unwrap();
    repo.atomic_join_lottery(&entry(&drawing.id,42),0).await.unwrap();
    seed(&*repo,"group",43,10).await;
    http.pause_member.store(true,Ordering::SeqCst);
    let draw_state=state.clone();
    let draw=tokio::spawn(async move {lottery::draw_lottery(&draw_state,"drawing").await});
    tokio::time::timeout(std::time::Duration::from_secs(5),http.entered.notified()).await.unwrap();
    let mut msg=message("开奖中",6); msg.from.as_mut().unwrap().id=43;
    lottery::handle_join_command(&state,&bot,&group,&tg,&msg,msg.from.as_ref().unwrap()).await.unwrap();
    assert_eq!(repo.get_member("group",43).await.unwrap().unwrap().points,10);
    assert_eq!(repo.list_lottery_entries("drawing").await.unwrap().len(),1);
    assert!(matches!(lottery::cancel_lottery(&state,"drawing").await,Err(AppError::Conflict(_))));
    http.resume.notify_one(); draw.await.unwrap().unwrap();
    assert_eq!(repo.get_lottery("drawing").await.unwrap().unwrap().status,"drawn");

    // Count-triggered drawing happens after releasing the enrollment guard.
    let mut counted=activity("counted","group",2); counted.draw_type="count".into(); counted.max_participants=Some(1);
    counted.conditions.join_command="满人开奖".into(); repo.create_lottery(&counted).await.unwrap();
    let mut msg=message("满人开奖",7); msg.from.as_mut().unwrap().id=43;
    lottery::handle_join_command(&state,&bot,&group,&tg,&msg,msg.from.as_ref().unwrap()).await.unwrap();
    assert_eq!(repo.get_lottery("counted").await.unwrap().unwrap().status,"drawn");
    assert_eq!(repo.get_member("group",43).await.unwrap().unwrap().points,8);

    // Partial cancellation failure remains retryable and never refunds an
    // already refunded member twice.
    for user in [44,45] {seed(&*repo,"group",user,10).await;}
    let refund=activity("refund","group",2); repo.create_lottery(&refund).await.unwrap();
    let first=entry("refund",44); let mut second=entry("refund",45); second.created_at=2;
    repo.atomic_join_lottery(&first,0).await.unwrap(); repo.atomic_join_lottery(&second,0).await.unwrap();
    let db=sqlx::SqlitePool::connect(&format!("sqlite://{}",path.display())).await.unwrap();
    sqlx::query("CREATE TRIGGER reject_lottery_refund BEFORE INSERT ON points_ledger WHEN NEW.source='lottery_refund' AND NEW.tg_user_id=45 BEGIN SELECT RAISE(ABORT, 'injected refund failure'); END").execute(&db).await.unwrap();
    assert!(lottery::cancel_lottery(&state,"refund").await.is_err());
    assert_eq!(repo.get_lottery("refund").await.unwrap().unwrap().status,"active");
    assert_eq!(repo.get_member("group",44).await.unwrap().unwrap().points,10);
    assert_eq!(repo.get_member("group",45).await.unwrap().unwrap().points,8);
    sqlx::query("DROP TRIGGER reject_lottery_refund").execute(&db).await.unwrap();
    lottery::cancel_lottery(&state,"refund").await.unwrap();
    assert_eq!(repo.get_lottery("refund").await.unwrap().unwrap().status,"cancelled");
    assert_eq!(repo.get_member("group",44).await.unwrap().unwrap().points,10);
    assert_eq!(repo.get_member("group",45).await.unwrap().unwrap().points,10);
    assert_eq!(repo.list_points_ledger("group",Some(44),100).await.unwrap().iter().filter(|e|e.source=="lottery_refund").count(),1);
    db.close().await;
    drop(state); drop(repo); let _=std::fs::remove_file(path);
}
