use crate::api::middleware::AuthUser;
use crate::crypto::{encrypt_aes_gcm, random_hex_token};
use crate::engine::private_bot_commands;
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
    if auth.is_super_admin() { return Ok(Json(json!({ "ok": true, "bots": bots }))); }
    let groups = state.storage.list_groups(None, auth.owner_scope()).await?;
    let visible: std::collections::HashSet<String> = groups.into_iter().filter(|g| !g.settings.removed_from_management).map(|g| g.bot_id).collect();
    let bots: Vec<Value> = bots.into_iter().filter(|bot| visible.contains(&bot.id)).map(|bot| json!({"id":bot.id,"name":bot.name,"username":bot.username,"tg_bot_id":bot.tg_bot_id,"is_active":bot.is_active})).collect();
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
    #[serde(default)]
    pub public_base_url: Option<String>,
}

fn default_mode() -> String {
    "webhook".to_string()
}

fn reception_succeeded(value: bool, action: &str) -> AppResult<()> {
    if value { Ok(()) } else {
        Err(AppError::Telegram(format!("Telegram did not confirm {action}")))
    }
}

pub async fn create_bot(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateBotReq>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let token = req.token.trim().to_string();
    if token.is_empty() {
        return Err(AppError::BadRequest("Bot token is required".into()));
    }

    if req.mode != "webhook" && req.mode != "polling" {
        return Err(AppError::BadRequest("Invalid bot reception mode".into()));
    }

    // Validate before persisting anything. An omitted URL falls back to the
    // configured public URL; never infer an external host from request headers.
    let webhook_base = if req.mode == "webhook" && !req.skip_verify {
        let raw = req.public_base_url.as_deref().filter(|s| !s.trim().is_empty())
            .unwrap_or(&state.public_url);
        if raw.trim().is_empty() { None } else { Some(webhook_base_url(raw)?) }
    } else { None };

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

    // A Telegram identity must not be polled by multiple registered records:
    // they would consume each other's updates and contend for one webhook.
    // The partial unique index also protects concurrent inserts; unverified
    // fixture ID 0 is deliberately excluded from the uniqueness rule.
    if tg_bot_id > 0 && state.storage.list_bots(None).await?.iter().any(|b| b.tg_bot_id == tg_bot_id) {
        return Err(AppError::Conflict("该 Telegram 机器人已注册，请勿重复添加".into()));
    }

    // getUpdates and webhooks are mutually exclusive. Opting into polling
    // explicitly takes over reception without discarding queued updates.
    // Offline fixture creation intentionally keeps skip_verify behavior.
    let polling_prepared = req.mode == "polling" && !req.skip_verify;
    if polling_prepared {
        let tg = state.tg_client_with_token(token.clone());
        reception_succeeded(tg.delete_webhook().await?, "disabling the webhook")?;
    }

    let now = Utc::now().timestamp();
    let mut bot = BotRecord {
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

    if let Err(error) = state.storage.create_bot(&bot).await {
        if polling_prepared {
            tracing::error!(error = %error, "Bot save failed after changing Telegram reception");
            return Err(AppError::Internal("Telegram webhook was disabled, but the bot could not be saved. Check Telegram reception settings before retrying.".into()));
        }
        return Err(error);
    }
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

    // Persist the bot before registering the webhook so immediate Telegram
    // updates can authenticate. A registration failure is a partial success,
    // not a failed create: callers must retry registration on this same bot.
    let webhook_setup = if req.mode != "webhook" {
        "not_requested"
    } else if req.skip_verify {
        "skipped"
    } else if let Some(base) = webhook_base {
        let result = set_webhook(State(state.clone()), auth, Path(bot.id.clone()),
            Json(SetWebhookReq { public_base_url: Some(base) })).await;
        if let Ok(Json(result)) = result {
            bot.webhook_url = result["webhook_url"].as_str().unwrap_or_default().to_owned();
            "registered"
        } else { "failed" }
    } else {
        "missing_url"
    };
    Ok(Json(json!({ "ok": true, "bot": bot, "webhook_setup": webhook_setup })))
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
    auth.require_super_admin()?;
    let mut bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;

    let previous = bot.clone();
    let requested_mode = req.mode.clone();
    let requested_active = req.is_active;
    let mut token_changed = false;
    if let Some(name) = req.name {
        if !name.trim().is_empty() {
            bot.name = name.trim().to_string();
        }
    }
    if let Some(token) = req.token {
        let t = token.trim();
        if !t.is_empty() {
            let me = state.tg_client_with_token(t.to_string()).get_me().await?;
            if previous.tg_bot_id != 0 && me.id != previous.tg_bot_id {
                return Err(AppError::BadRequest("新 Token 属于其他机器人；请单独添加该机器人".into()));
            }
            if me.id > 0 && state.storage.list_bots(None).await?.iter().any(|b| b.id != previous.id && b.tg_bot_id == me.id) {
                return Err(AppError::Conflict("该 Telegram 机器人已注册，请勿重复添加".into()));
            }
            bot.tg_bot_id = me.id;
            bot.username = me.username.unwrap_or_default();
            bot.token_encrypted = encrypt_aes_gcm(&state.app_secret, t)?;
            token_changed = true;
        }
    }
    if let Some(mode) = requested_mode.as_deref() {
        if mode != "polling" && mode != "webhook" {
            return Err(AppError::BadRequest("Invalid bot reception mode".into()));
        }
        bot.mode = mode.into();
    }
    if let Some(active) = req.is_active {
        bot.is_active = active;
    }
    let reconfigure = requested_mode.is_some() || token_changed ||
        (requested_active == Some(true) && !previous.is_active && bot.mode == "polling");
    if reconfigure {
        let tg = state.tg_client(&bot)?;
        if bot.mode == "polling" {
            reception_succeeded(tg.delete_webhook().await?, "disabling the webhook")?;
            bot.webhook_url.clear();
        } else {
            if bot.webhook_url.trim().is_empty() {
                return Err(AppError::BadRequest("请通过设置 Webhook 注册公网地址".into()));
            }
            reception_succeeded(tg.set_webhook(&bot.webhook_url, &bot.webhook_secret).await?, "setting the webhook")?;
        }
        bot.last_error = None;
    }
    bot.updated_at = Utc::now().timestamp();
    if let Err(error) = state.storage.update_bot(&bot).await {
        if reconfigure {
            tracing::error!(error = %error, "Bot save failed after changing Telegram reception");
            return Err(AppError::Internal("Telegram reception settings changed but the bot could not be saved. Reconcile the webhook and mode before retrying.".into()));
        }
        return Err(error);
    }
    Ok(Json(json!({ "ok": true, "bot": bot })))
}

pub async fn delete_bot(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let _bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    state.storage.delete_bot(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct SetWebhookReq {
    pub public_base_url: Option<String>,
}

fn webhook_base_url(raw: &str) -> AppResult<String> {
    let base = raw.trim().trim_end_matches('/');
    let uri: axum::http::Uri = base.parse().map_err(|_| AppError::BadRequest("Webhook 地址格式无效".into()))?;
    let authority = uri.authority().ok_or_else(|| AppError::BadRequest("Webhook 需要公网 HTTPS 域名".into()))?;
    if uri.scheme_str() != Some("https") || authority.host().is_empty()
        || authority.as_str().contains('@') || base.contains('#')
        || uri.path_and_query().and_then(|p| p.query()).is_some()
    {
        return Err(AppError::BadRequest("Webhook 需要不含账号、查询参数或片段的公网 HTTPS 地址".into()));
    }
    if authority.host().eq_ignore_ascii_case("localhost")
        || authority.host() == "127.0.0.1" || authority.host() == "[::1]"
    {
        return Err(AppError::BadRequest("Telegram 无法访问本机地址，请填写公网 HTTPS 域名".into()));
    }
    if let Some(port) = authority.port_u16() {
        if !matches!(port, 443 | 80 | 88 | 8443) {
            return Err(AppError::BadRequest("Telegram Webhook 仅支持端口 443、80、88 或 8443".into()));
        }
    } else if authority.port().is_some() {
        return Err(AppError::BadRequest("Webhook 端口无效".into()));
    }
    Ok(base.to_owned())
}

/// Returns Telegram's view of update delivery; this is not a poller-health check.
pub async fn reception_status(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let bot = crate::api::middleware::ensure_bot_access(&state, &auth, &id).await?;
    let info = state.tg_client(&bot)?.get_webhook_info().await?;
    let configured = !info.url.is_empty();
    let matches = if bot.mode == "polling" {
        !configured
    } else {
        configured && !bot.webhook_url.is_empty() && info.url == bot.webhook_url
    };
    // Telegram's omitted or empty list uses its default, which includes
    // my_chat_member. A non-empty list explicitly restricts delivery.
    let membership_updates_enabled = info.allowed_updates.as_ref().map_or(true, |updates| {
        updates.is_empty() || updates.iter().any(|u| u == "my_chat_member")
    });
    Ok(Json(json!({
        "ok": true,
        "mode": bot.mode,
        "webhook_configured": configured,
        "webhook_matches": matches,
        "membership_updates_enabled": membership_updates_enabled,
        "pending_update_count": info.pending_update_count,
        "last_error_date": info.last_error_date,
        "last_error_message": info.last_error_message,
        "allowed_updates": info.allowed_updates,
    })))
}

/// Refresh the bot identity for old installations created without getMe.
pub async fn sync_profile(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let bot = crate::api::middleware::ensure_bot_access(&state, &auth, &id).await?;
    let me = state.tg_client(&bot)?.get_me().await?;
    if !me.is_bot || me.id <= 0 {
        return Err(AppError::Telegram("Telegram 返回的机器人身份无效".into()));
    }
    if bot.tg_bot_id != 0 && bot.tg_bot_id != me.id {
        return Err(AppError::Conflict("Token 与已保存的机器人身份不一致".into()));
    }
    if state.storage.list_bots(None).await?.iter().any(|other| other.id != bot.id && other.tg_bot_id == me.id) {
        return Err(AppError::Conflict("该 Telegram 机器人已注册，请勿重复添加".into()));
    }
    let username = me.username.unwrap_or_default();
    if !state.storage.set_bot_identity_if_unchanged(
        &bot.id, &bot.token_encrypted, bot.tg_bot_id, me.id, &username, Utc::now().timestamp()
    ).await? {
        return Err(AppError::Conflict("机器人凭据或身份已变更，请刷新后重试".into()));
    }
    let bot = crate::api::middleware::ensure_bot_access(&state, &auth, &id).await?;
    Ok(Json(json!({"ok":true,"bot":bot})))
}

pub async fn set_webhook(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<SetWebhookReq>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let mut bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;

    let base = req
        .public_base_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| state.public_url.clone());
    if base.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Public HTTPS URL is required to register webhook".into(),
        ));
    }

    let base = webhook_base_url(&base)?;
    let url = format!("{}/api/webhook/{}", base, bot.id);
    let tg = state.tg_client(&bot)?;
    reception_succeeded(tg.set_webhook(&url, &bot.webhook_secret).await?, "setting the webhook")?;

    bot.webhook_url = url.clone();
    bot.mode = "webhook".to_string();
    bot.last_error = None;
    bot.updated_at = Utc::now().timestamp();
    if let Err(error) = state.storage.update_bot(&bot).await {
        tracing::error!(error = %error, "Bot save failed after registering Telegram webhook");
        return Err(AppError::Internal("Telegram webhook was registered but the bot could not be saved. Reconcile the webhook and mode before retrying.".into()));
    }

    Ok(Json(json!({ "ok": true, "webhook_url": url })))
}

pub async fn sync_commands(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let bot = state
        .storage
        .get_bot(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    let tg = state.tg_client(&bot)?;
    // Clear broad legacy scopes first so old all-group menus cannot expose
    // management commands while per-group menus are being rebuilt.
    tg.delete_my_commands_scoped(&crate::telegram::BotCommandScope::AllGroupChats).await?;
    tg.delete_my_commands_scoped(&crate::telegram::BotCommandScope::AllChatAdministrators).await?;
    tg.delete_my_commands_scoped(&crate::telegram::BotCommandScope::Default).await?;
    reception_succeeded(
        tg.set_my_commands_scoped(&crate::telegram::BotCommandScope::AllPrivateChats, &private_bot_commands()).await?,
        "setting private bot commands",
    )?;

    let groups = state.storage.list_groups(Some(&id), None).await?;
    let mut synced = 0usize;
    let mut failed = Vec::new();
    for group in groups {
        if !matches!(group.chat_type.as_str(), "group" | "supergroup") {
            continue;
        }
        let member_scope = crate::telegram::BotCommandScope::Chat { chat_id: group.tg_chat_id };
        let admin_scope = crate::telegram::BotCommandScope::ChatAdministrators { chat_id: group.tg_chat_id };
        let result = if group.is_active && !group.settings.removed_from_management && matches!(group.chat_type.as_str(), "group" | "supergroup") {
            crate::engine::sync_group_bot_commands(&tg, group.tg_chat_id, &group.settings.bot_commands).await
        } else {
            let first = tg.delete_my_commands_scoped(&member_scope).await;
            let second = tg.delete_my_commands_scoped(&admin_scope).await;
            first.and(second).map(|_| ())
        };
        match result {
            Ok(()) => synced += 1,
            Err(error) => {
                tracing::warn!(bot_id=%id,group_id=%group.id,error=%error,"Failed to sync one group's Telegram command scopes");
                failed.push(json!({"group_id":group.id,"title":group.title,"error":error.to_string()}));
            }
        }
    }
    Ok(Json(json!({ "ok": failed.is_empty(), "groups_synced": synced, "failures": failed })))
}
