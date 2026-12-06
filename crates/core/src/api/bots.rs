use crate::api::middleware::AuthUser;
use crate::crypto::{encrypt_aes_gcm, random_hex_token};
use crate::engine::default_bot_commands;
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, BotRecord};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

pub async fn list_bots(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Value>> {
    let bots = state.storage.list_bots(auth.owner_scope()).await?;
    Ok(Json(json!({ "ok": true, "bots": bots })))
}

#[derive(Deserialize)]
pub struct CreateBotReq {
    pub name: String,
    pub token: String,
    #[serde(default = "default_mode")]
    pub mode: String, // webhook | polling
    #[serde(default)]
    pub skip_verify: bool,
}

fn default_mode() -> String {
    "webhook".to_string()
}

pub async fn create_bot(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateBotReq>,
) -> AppResult<Json<Value>> {
    let token = req.token.trim().to_string();
    if token.is_empty() {
        return Err(AppError::BadRequest("Bot token is required".into()));
    }

    // Enforce global tenant bot quota for non-super-admins
    if !auth.is_super_admin() {
        let sys = state.storage.get_system_settings().await?;
        let existing = state.storage.list_bots(Some(&auth.0.sub)).await?;
        if sys.max_bots_per_tenant > 0 && (existing.len() as i64) >= sys.max_bots_per_tenant {
            return Err(AppError::Forbidden(format!(
                "已达到管理员配额上限（最多 {} 个机器人），请联系超级管理员调整全局配额",
                sys.max_bots_per_tenant
            )));
        }
    }

    let (tg_bot_id, username, display_name) = if req.skip_verify {
        (0, String::new(), req.name.trim().to_string())
    } else {
        let tg = state.tg_client_with_token(token.clone());
        let me = tg.get_me().await?;
        let name = if req.name.trim().is_empty() {
            me.display_name()
        } else {
            req.name.trim().to_string()
        };
        (me.id, me.username.unwrap_or_default(), name)
    };

    let now = Utc::now().timestamp();
    let bot = BotRecord {
        id: Uuid::new_v4().to_string(),
        owner_user_id: auth.0.sub.clone(),
        name: display_name,
        username,
        tg_bot_id,
        token_encrypted: encrypt_aes_gcm(&state.app_secret, &token)?,
        webhook_secret: random_hex_token(24),
        webhook_url: String::new(),
        mode: if req.mode == "polling" {
            "polling".into()
        } else {
            "webhook".into()
        },
        is_active: true,
        last_error: None,
        created_at: now,
        updated_at: now,
    };

    state.storage.create_bot(&bot).await?;
    let _ = state
        .storage
        .add_audit_log(&AuditLog {
            id: Uuid::new_v4().to_string(),
            user_id: Some(auth.0.sub.clone()),
            username: auth.0.username.clone(),
            action: "bot.create".into(),
            target_type: "bot".into(),
            target_id: bot.id.clone(),
            detail: format!("Added bot {} (@{})", bot.name, bot.username),
            created_at: now,
        })
        .await;

    Ok(Json(json!({ "ok": true, "bot": bot })))
}

#[derive(Deserialize)]
pub struct UpdateBotReq {
    pub name: Option<String>,
    pub token: Option<String>,
    pub mode: Option<String>,
    pub is_active: Option<bool>,
}

pub async fn update_bot(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotReq>,
) -> AppResult<Json<Value>> {
    let mut bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    if !auth.is_super_admin() && bot.owner_user_id != auth.0.sub {
        return Err(AppError::Forbidden("Not owner of this bot".into()));
    }

    if let Some(name) = req.name {
        if !name.trim().is_empty() {
            bot.name = name.trim().to_string();
        }
    }
    if let Some(token) = req.token {
        let t = token.trim();
        if !t.is_empty() {
            bot.token_encrypted = encrypt_aes_gcm(&state.app_secret, t)?;
        }
    }
    if let Some(mode) = req.mode {
        bot.mode = if mode == "polling" {
            "polling".into()
        } else {
            "webhook".into()
        };
    }
    if let Some(active) = req.is_active {
        bot.is_active = active;
    }
    bot.updated_at = Utc::now().timestamp();
    state.storage.update_bot(&bot).await?;
    Ok(Json(json!({ "ok": true, "bot": bot })))
}

pub async fn delete_bot(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    if !auth.is_super_admin() && bot.owner_user_id != auth.0.sub {
        return Err(AppError::Forbidden("Not owner of this bot".into()));
    }
    state.storage.delete_bot(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct SetWebhookReq {
    pub public_base_url: Option<String>,
}

pub async fn set_webhook(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<SetWebhookReq>,
) -> AppResult<Json<Value>> {
    let mut bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    if !auth.is_super_admin() && bot.owner_user_id != auth.0.sub {
        return Err(AppError::Forbidden("Not owner of this bot".into()));
    }

    let base = req
        .public_base_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| state.public_url.clone());
    if base.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Public HTTPS URL is required to register webhook".into(),
        ));
    }

    let url = format!("{}/api/webhook/{}", base.trim_end_matches('/'), bot.id);
    let tg = state.tg_client(&bot)?;
    tg.set_webhook(&url, &bot.webhook_secret).await?;

    bot.webhook_url = url.clone();
    bot.mode = "webhook".to_string();
    bot.last_error = None;
    bot.updated_at = Utc::now().timestamp();
    state.storage.update_bot(&bot).await?;

    Ok(Json(json!({ "ok": true, "webhook_url": url })))
}

pub async fn sync_commands(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    if !auth.is_super_admin() && bot.owner_user_id != auth.0.sub {
        return Err(AppError::Forbidden("Not owner of this bot".into()));
    }
    let tg = state.tg_client(&bot)?;
    tg.set_my_commands(&default_bot_commands()).await?;
    Ok(Json(json!({ "ok": true })))
}
