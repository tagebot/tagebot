use crate::storage_sqlite::SqliteStorage;
use async_trait::async_trait;
use axum::{extract::{Path, State}, Json};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tagebot_core::{
    api::{bot_group_sync::{sync_group, SyncGroupReq}, middleware::AuthUser},
    crypto::{encrypt_aes_gcm, JwtClaims},
    error::{AppError, AppResult},
    models::BotRecord,
    state::AppState,
    traits::{HttpClient, StorageRepo},
};
use uuid::Uuid;

struct FakeTelegram { status: Mutex<&'static str> }
#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        match url.rsplit('/').next().unwrap_or("") {
            "getMe" => Ok(json!({"ok":true,"result":{"id":123,"is_bot":true,"first_name":"Bot"}})),
            "getChat" => Ok(json!({"ok":true,"result":{"id":body["chat_id"],"type":"supergroup","title":"Test group"}})),
            "getChatMember" => Ok(json!({"ok":true,"result":{"status":*self.status.lock().unwrap(),"user":{"id":123,"is_bot":true,"first_name":"Bot"}}})),
            _ => Err(AppError::Telegram("unexpected test request".into())),
        }
    }
    async fn get_json(&self, _: &str) -> AppResult<Value> { Err(AppError::Telegram("unexpected".into())) }
}

fn auth(owner: &str) -> AuthUser {
    AuthUser(JwtClaims {sub:owner.into(), username:owner.into(), role:if owner == "owner" {"super_admin"} else {"tenant_admin"}.into(), exp:9999999999, iat:1, account_version:Some(1)})
}

async fn request(state: &AppState, owner: &str, id: &str) -> AppResult<Json<Value>> {
    sync_group(State(state.clone()), auth(owner), Path("bot".into()), Json(SyncGroupReq {chat_id:id.into()})).await
}

#[tokio::test]
async fn manual_group_sync_requires_ownership_and_current_membership() {
    let path = std::env::temp_dir().join(format!("tagebot-group-sync-{}.db", Uuid::new_v4()));
    let storage = Arc::new(SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap());
    let secret = "test-secret";
    let bot = BotRecord {id:"bot".into(),owner_user_id:"owner".into(),name:"test".into(),username:"testbot".into(),
        tg_bot_id:123,token_encrypted:encrypt_aes_gcm(secret,"fake-token").unwrap(),webhook_secret:"test".into(),
        webhook_url:String::new(),mode:"polling".into(),is_active:true,last_error:None,created_at:1,updated_at:1};
    storage.create_bot(&bot).await.unwrap();
    let http = Arc::new(FakeTelegram {status:Mutex::new("member")});
    let state = AppState {storage:storage.clone(), http:http.clone(), app_secret:secret.into(),public_url:String::new()};
    assert!(matches!(request(&state,"other","-1001234567890").await,Err(AppError::Forbidden(_))));
    assert!(matches!(request(&state,"owner","123").await,Err(AppError::BadRequest(_))));
    *http.status.lock().unwrap() = "left";
    assert!(matches!(request(&state,"owner","-1001234567890").await,Err(AppError::Forbidden(_))));
    assert!(storage.get_group_by_chat("bot",-1001234567890).await.unwrap().is_none());
    *http.status.lock().unwrap() = "administrator";
    let _ = request(&state,"owner","-1001234567890").await.unwrap();
    let before = storage.get_group_by_chat("bot",-1001234567890).await.unwrap().unwrap();
    assert_eq!(before.title,"Test group");
    assert!(before.is_active);
    let _ = request(&state,"owner","-1001234567890").await.unwrap();
    assert_eq!(storage.get_group_by_chat("bot",-1001234567890).await.unwrap().unwrap().id,before.id);
    drop(state); drop(storage);
    let _ = std::fs::remove_file(path);
}
