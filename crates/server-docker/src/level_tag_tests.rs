//! Telegram member-tag reconciliation against an isolated SQLite database.
use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}};
use tagebot_core::{api::{members::sync_level_tag, middleware::AuthUser},
    crypto::{encrypt_aes_gcm, JwtClaims}, engine::{levels, scheduler},
    error::{AppError, AppResult}, models::{BotRecord, GroupRecord, GroupSettings},
    state::AppState, traits::{HttpClient, StorageRepo}};
use uuid::Uuid;

#[derive(Default)]
struct FakeTelegram {
    allowed: AtomicBool,
    fail_write: AtomicBool,
    roles: Mutex<HashMap<i64, (String, Option<String>)>>,
    calls: Mutex<Vec<(String, Value)>>,
}

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let method = url.rsplit('/').next().unwrap();
        self.calls.lock().unwrap().push((method.into(), body.clone()));
        let uid = body["user_id"].as_i64().unwrap_or_default();
        match method {
            "getChatMember" if uid == 900 => Ok(json!({"ok":true,"result":{
                "status":"administrator", "can_manage_tags":self.allowed.load(Ordering::SeqCst),
                "user":{"id":uid,"is_bot":true,"first_name":"Bot"}}})),
            "getChatMember" => {
                let (role, tag) = self.roles.lock().unwrap().get(&uid).cloned()
                    .unwrap_or_else(|| ("member".into(), None));
                Ok(json!({"ok":true,"result":{"status":role,"tag":tag,"is_member":true,
                    "user":{"id":uid,"is_bot":false,"first_name":"Member"}}}))
            },
            "setChatMemberTag" => {
                if self.fail_write.load(Ordering::SeqCst) {
                    return Err(AppError::Telegram("temporary network error".into()));
                }
                let tag = body["tag"].as_str().unwrap().to_owned();
                self.roles.lock().unwrap().insert(uid, ("member".into(), Some(tag)));
                Ok(json!({"ok":true,"result":true}))
            },
            _ => Err(AppError::Telegram(format!("unexpected {method}"))),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected GET".into())) }
}

struct Fixture { state: AppState, http: Arc<FakeTelegram>, bot: BotRecord, group: GroupRecord, db: sqlx::SqlitePool, path: PathBuf }
impl Fixture {
    async fn new() -> Self {
        let path = std::env::temp_dir().join(format!("tagebot-level-tags-{}.db", Uuid::new_v4()));
        let url = format!("sqlite://{}", path.display());
        let storage = Arc::new(SqliteStorage::connect(&url).await.unwrap());
        let db = sqlx::SqlitePool::connect(&url).await.unwrap();
        let http = Arc::new(FakeTelegram::default());
        http.allowed.store(true, Ordering::SeqCst);
        let state = AppState {storage:storage.clone(),http:http.clone(),app_secret:"test-secret".into(),public_url:String::new()};
        let bot = BotRecord {id:"bot".into(),owner_user_id:"owner".into(),name:"Bot".into(),username:"testbot".into(),
            tg_bot_id:900,token_encrypted:encrypt_aes_gcm("test-secret","test-token").unwrap(),webhook_secret:"fixture".into(),
            webhook_url:String::new(),mode:"polling".into(),is_active:true,last_error:None,created_at:1,updated_at:1};
        storage.create_bot(&bot).await.unwrap();
        let settings = GroupSettings {telegram_level_tags_enabled:true,..GroupSettings::default()};
        let group = GroupRecord {id:"group".into(),bot_id:bot.id.clone(),tg_chat_id:-100123,
            title:"Group".into(),chat_type:"supergroup".into(),is_forum:false,is_active:true,settings,created_at:1,updated_at:1};
        storage.upsert_group(&group).await.unwrap();
        for uid in [12,3,8] {
            sqlx::query("INSERT INTO group_members (id,group_id,tg_user_id,points,joined_at,updated_at) VALUES (?, 'group', ?,100,1,1)")
                .bind(format!("member-{uid}")).bind(uid).execute(&db).await.unwrap();
        }
        Self {state,http,bot,group,db,path}
    }
    fn writes(&self) -> Vec<Value> { self.http.calls.lock().unwrap().iter().filter(|(method,_)|method=="setChatMemberTag").map(|(_,body)|body.clone()).collect() }
    async fn clean(self) { let path=self.path.clone(); self.db.close().await; drop(self); let _=std::fs::remove_file(path); }
}

#[tokio::test]
async fn level_tags_require_opt_in_permission_and_skip_admins() {
    let mut f=Fixture::new().await;
    f.group.settings.telegram_level_tags_enabled=false;
    assert!(matches!(levels::sync_member(&f.state,&f.group,&f.bot,3).await,Err(AppError::BadRequest(_))));
    assert!(f.http.calls.lock().unwrap().is_empty());
    f.group.settings.telegram_level_tags_enabled=true;
    f.http.allowed.store(false,Ordering::SeqCst);
    assert!(matches!(levels::sync_member(&f.state,&f.group,&f.bot,3).await,Err(AppError::Forbidden(_))));
    assert!(f.writes().is_empty());
    f.http.allowed.store(true,Ordering::SeqCst);
    f.http.roles.lock().unwrap().insert(3,("administrator".into(),Some("人工头衔".into())));
    assert_eq!(levels::sync_member(&f.state,&f.group,&f.bot,3).await.unwrap()["status"],"skipped");
    assert!(f.writes().is_empty());
    f.clean().await;
}

#[tokio::test]
async fn level_tags_use_current_balance_downgrade_and_avoid_redundant_writes() {
    let f=Fixture::new().await;
    let result=levels::sync_member(&f.state,&f.group,&f.bot,3).await.unwrap();
    assert_eq!(result["tag"],"青铜成员");
    assert_eq!(f.writes().len(),1);
    assert_eq!(levels::sync_member(&f.state,&f.group,&f.bot,3).await.unwrap()["status"],"unchanged");
    assert_eq!(f.writes().len(),1);
    sqlx::query("UPDATE group_members SET points=0 WHERE group_id='group' AND tg_user_id=3").execute(&f.db).await.unwrap();
    assert_eq!(levels::sync_member(&f.state,&f.group,&f.bot,3).await.unwrap()["tag"],"社群新人");
    assert_eq!(f.writes().len(),2);
    f.clean().await;
}

#[tokio::test]
async fn telegram_member_tag_prefers_assigned_custom_tag_and_restores_level_when_removed() {
    use tagebot_core::api::members::{set_member_custom_tags,SetMemberTagsReq};
    use tagebot_core::models::CustomUserTag;
    let mut f=Fixture::new().await;
    let group_id=format!("tag-test-{}",Uuid::new_v4());
    sqlx::query("UPDATE group_members SET group_id=? WHERE group_id='group'").bind(&group_id).execute(&f.db).await.unwrap();
    sqlx::query("UPDATE groups SET id=? WHERE id='group'").bind(&group_id).execute(&f.db).await.unwrap();
    f.group.id=group_id.clone();
    f.group.settings.custom_user_tags=vec![CustomUserTag{id:"dealer".into(),label:"车商认证".into()},CustomUserTag{id:"verified".into(),label:"认证用户".into()}];
    f.state.storage.update_group_settings(&f.group.id,&f.group.settings).await.unwrap();
    // The configured order is stable even when assignments arrive in a different order.
    f.state.storage.grant_group_access(&tagebot_core::models::GroupAccessGrant{group_id:group_id.clone(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    let auth=AuthUser(JwtClaims{sub:"owner".into(),username:"owner".into(),role:"tenant_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)});
    let Json(saved)=set_member_custom_tags(State(f.state.clone()),auth,Path((group_id.clone(),3)),Json(SetMemberTagsReq{tag_ids:vec!["verified".into(),"dealer".into()]})).await.unwrap();
    assert!(saved["warning"].is_null());
    assert_eq!(f.writes().last().unwrap()["tag"],"车商认证");
    assert_eq!(levels::sync_member(&f.state,&f.group,&f.bot,3).await.unwrap()["tag"],"车商认证");
    sqlx::query("UPDATE group_members SET points=0 WHERE group_id=? AND tg_user_id=3").bind(&group_id).execute(&f.db).await.unwrap();
    assert_eq!(levels::sync_member(&f.state,&f.group,&f.bot,3).await.unwrap()["tag"],"车商认证");
    f.state.storage.set_member_custom_tag_ids(&group_id,3,&[]).await.unwrap();
    assert_eq!(levels::sync_member(&f.state,&f.group,&f.bot,3).await.unwrap()["tag"],"社群新人");
    f.group.settings.custom_user_tags[0].label="认证😀".into();
    f.state.storage.update_group_settings(&f.group.id,&f.group.settings).await.unwrap();
    f.state.storage.set_member_custom_tag_ids(&group_id,3,&["dealer".into()]).await.unwrap();
    let count=f.writes().len();
    assert!(matches!(levels::sync_member(&f.state,&f.group,&f.bot,3).await,Err(AppError::BadRequest(_))));
    assert_eq!(f.writes().len(),count);
    f.clean().await;
}

#[tokio::test]
async fn level_jobs_are_unique_durable_paginated_and_retry_permission_failures() {
    let f=Fixture::new().await;
    f.state.storage.save_level_sync_job("group",0,1,None).await.unwrap();
    f.state.storage.save_level_sync_job("group",0,1,None).await.unwrap();
    let jobs=f.state.storage.due_level_sync_jobs(i64::MAX).await.unwrap();
    assert_eq!(jobs.len(),1);
    f.http.allowed.store(false,Ordering::SeqCst);
    scheduler::run_due_level_jobs(&f.state).await.unwrap();
    let job=f.state.storage.due_level_sync_jobs(i64::MAX).await.unwrap().remove(0);
    assert_eq!(job.status,"pending");
    assert!(job.last_error.is_some());
    assert_eq!(serde_json::from_str::<Value>(&job.payload_json).unwrap()["after_user_id"],0);
    f.http.allowed.store(true,Ordering::SeqCst);
    levels::run_batch(&f.state,&serde_json::from_str(&job.payload_json).unwrap()).await.unwrap();
    assert_eq!(f.writes().iter().map(|v|v["user_id"].as_i64().unwrap()).collect::<Vec<_>>(),vec![3,8]);
    let job=f.state.storage.due_level_sync_jobs(i64::MAX).await.unwrap().remove(0);
    assert_eq!(serde_json::from_str::<Value>(&job.payload_json).unwrap()["after_user_id"],8);
    // Continuing from durable data, with a fresh state value, not an in-memory cursor.
    let state=f.state.clone();
    levels::run_batch(&state,&serde_json::from_str(&job.payload_json).unwrap()).await.unwrap();
    assert_eq!(f.writes().last().unwrap()["user_id"],12);
    let job=f.state.storage.due_level_sync_jobs(i64::MAX).await.unwrap().remove(0);
    assert_eq!(serde_json::from_str::<Value>(&job.payload_json).unwrap()["after_user_id"],0);
    f.http.fail_write.store(true,Ordering::SeqCst);
    f.http.roles.lock().unwrap().clear();
    levels::run_batch(&state,&json!({"group_id":"group","after_user_id":0})).await.unwrap();
    let jobs=f.state.storage.due_level_sync_jobs(i64::MAX).await.unwrap();
    assert_eq!(jobs.len(),1);
    assert!(jobs[0].last_error.is_some());
    let mut settings=f.group.settings.clone(); settings.telegram_level_tags_enabled=false;
    f.state.storage.update_group_settings("group",&settings).await.unwrap();
    f.http.calls.lock().unwrap().clear();
    levels::run_batch(&state,&json!({"group_id":"group","after_user_id":0})).await.unwrap();
    assert!(f.http.calls.lock().unwrap().is_empty());
    drop(state); f.clean().await;
}

#[tokio::test]
async fn manual_tag_api_checks_group_owner_before_calling_telegram() {
    let f=Fixture::new().await;
    let mut auth=AuthUser(JwtClaims {sub:"other".into(),username:"other".into(),role:"tenant_admin".into(),exp:i64::MAX,iat:1,account_version:Some(1)});
    assert!(matches!(sync_level_tag(State(f.state.clone()),auth.clone(),Path(("group".into(),3))).await,Err(AppError::Forbidden(_))));
    assert!(f.http.calls.lock().unwrap().is_empty());
    f.state.storage.grant_group_access(&tagebot_core::models::GroupAccessGrant{group_id:"group".into(),user_id:"owner".into(),granted_by:"root".into(),created_at:1}).await.unwrap();
    auth.0.sub="owner".into();
    let Json(result)=sync_level_tag(State(f.state.clone()),auth,Path(("group".into(),3))).await.unwrap();
    assert_eq!(result["ok"],true);
    assert_eq!(result["status"],"updated");
    f.clean().await;
}
