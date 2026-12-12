use crate::api::middleware::{validate_account, AuthUser};
use crate::api::login_security::{self, ClientIp};
use crate::crypto::{
    decrypt_aes_gcm, generate_totp_secret, hash_password, sign_jwt, verify_password, verify_totp,
    JwtClaims,
};
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, GroupAccessGrant, TelegramGroupAccessRequest, User};
use crate::state::AppState;
use axum::{extract::State, Json};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone)]
struct TelegramIdentity {
    id: i64,
    username: String,
    display_name: String,
}

fn telegram_value(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn verify_telegram_login_data(auth_data: &Value, bot_token: &str, now: i64) -> AppResult<TelegramIdentity> {
    let fields = auth_data.as_object().ok_or_else(|| AppError::BadRequest("Telegram 登录数据格式无效".into()))?;
    let provided_hash = fields.get("hash").and_then(Value::as_str)
        .ok_or_else(|| AppError::Unauthorized("Telegram 登录签名缺失".into()))?;
    let provided_hash = hex::decode(provided_hash).map_err(|_| AppError::Unauthorized("Telegram 登录签名格式无效".into()))?;
    let mut data_check: Vec<(String, String)> = Vec::with_capacity(fields.len().saturating_sub(1));
    for (key, value) in fields {
        if key == "hash" { continue; }
        let value = telegram_value(value).ok_or_else(|| AppError::BadRequest("Telegram 登录字段格式无效".into()))?;
        data_check.push((key.clone(), value));
    }
    data_check.sort_by(|a, b| a.0.cmp(&b.0));
    let data_check_string = data_check.into_iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join("\n");
    let secret_key = Sha256::digest(bot_token.as_bytes());
    let mut mac = HmacSha256::new_from_slice(&secret_key).map_err(|_| AppError::Internal("Telegram 登录校验初始化失败".into()))?;
    mac.update(data_check_string.as_bytes());
    mac.verify_slice(&provided_hash).map_err(|_| AppError::Unauthorized("Telegram 登录签名校验失败".into()))?;

    let auth_date = fields.get("auth_date").and_then(telegram_value).and_then(|v| v.parse::<i64>().ok())
        .ok_or_else(|| AppError::Unauthorized("Telegram 登录时间缺失".into()))?;
    if auth_date > now + 60 || now.saturating_sub(auth_date) > 300 {
        return Err(AppError::Unauthorized("Telegram 登录已过期，请重新点击登录".into()));
    }
    let id = fields.get("id").and_then(telegram_value).and_then(|v| v.parse::<i64>().ok())
        .filter(|id| *id > 0).ok_or_else(|| AppError::Unauthorized("Telegram 用户 ID 无效".into()))?;
    let first_name = fields.get("first_name").and_then(Value::as_str).unwrap_or("").trim();
    let last_name = fields.get("last_name").and_then(Value::as_str).unwrap_or("").trim();
    let display_name = [first_name, last_name].into_iter().filter(|name| !name.is_empty()).collect::<Vec<_>>().join(" ");
    Ok(TelegramIdentity {
        id,
        username: fields.get("username").and_then(Value::as_str).unwrap_or("").trim().trim_start_matches('@').to_string(),
        display_name: if display_name.is_empty() { format!("Telegram 用户 {id}") } else { display_name },
    })
}

async fn telegram_login_bot(state: &AppState) -> AppResult<(crate::models::BotRecord, String)> {
    let settings = state.storage.get_system_settings().await?;
    if !settings.telegram_login_enabled {
        return Err(AppError::Forbidden("管理员尚未开启 Telegram 登录".into()));
    }
    let bot_id = settings.telegram_login_bot_id.as_deref().filter(|id| !id.trim().is_empty())
        .ok_or_else(|| AppError::BadRequest("Telegram 登录尚未绑定登录机器人".into()))?;
    let bot = state.storage.get_bot(bot_id).await?.filter(|bot| bot.is_active && bot.tg_bot_id > 0 && !bot.username.trim().is_empty())
        .ok_or_else(|| AppError::BadRequest("Telegram 登录机器人不可用，请联系超级管理员".into()))?;
    let token = decrypt_aes_gcm(&state.app_secret, &bot.token_encrypted)?;
    Ok((bot, token))
}

async fn find_or_create_telegram_user(state: &AppState, identity: &TelegramIdentity) -> AppResult<User> {
    if let Some(user) = state.storage.get_user_by_telegram_id(identity.id).await? {
        if !user.is_active { return Err(AppError::Forbidden("该后台账号已停用".into())); }
        return Ok(user);
    }
    let now = Utc::now().timestamp();
    let username = format!("tg_{}", identity.id);
    if state.storage.get_user_by_username(&username).await?.is_some() {
        return Err(AppError::Conflict("Telegram 登录账号标识发生冲突，请联系超级管理员处理".into()));
    }
    let user = User {
        id: Uuid::new_v4().to_string(),
        username,
        password_hash: hash_password(&Uuid::new_v4().to_string()),
        role: "group_mod".to_string(),
        totp_secret: None,
        totp_enabled: false,
        telegram_id: Some(identity.id),
        is_active: true,
        created_at: now,
        updated_at: now,
    };
    match state.storage.create_user(&user).await {
        Ok(()) => Ok(user),
        Err(error) => match state.storage.get_user_by_telegram_id(identity.id).await? {
            Some(existing) if existing.is_active => Ok(existing),
            Some(_) => Err(AppError::Forbidden("该后台账号已停用".into())),
            None => Err(error),
        },
    }
}

fn user_has_group_grant(grants: &[GroupAccessGrant], group_id: &str) -> bool {
    grants.iter().any(|grant| grant.group_id == group_id)
}

pub async fn telegram_login_config(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let settings = state.storage.get_system_settings().await?;
    let bot = match settings.telegram_login_bot_id.as_deref() {
        Some(id) => state.storage.get_bot(id).await?,
        None => None,
    };
    let available = bot.as_ref().is_some_and(|b| b.is_active && b.tg_bot_id > 0 && !b.username.trim().is_empty());
    Ok(Json(json!({
        "ok": true,
        "enabled": settings.telegram_login_enabled && available,
        "bot_username": bot.filter(|b| b.is_active).map(|b| b.username),
        "owner_approval_required": settings.telegram_owner_approval_required,
    })))
}

#[derive(Deserialize)]
pub struct TelegramLoginReq {
    pub auth_data: Value,
    pub group_id: Option<String>,
    pub totp_code: Option<String>,
}

pub async fn telegram_login(State(state): State<AppState>, ClientIp(ip): ClientIp, Json(req): Json<TelegramLoginReq>) -> AppResult<Json<Value>> {
    login_security::enforce_ip_access(&state, &ip).await?;
    let (login_bot, login_token) = telegram_login_bot(&state).await?;
    let identity = match verify_telegram_login_data(&req.auth_data, &login_token, Utc::now().timestamp()) {
        Ok(identity) => identity,
        Err(error) => {
            if matches!(error, AppError::Unauthorized(_)) { login_security::record_failure(&state, &ip).await?; }
            return Err(error);
        }
    };
    let result = telegram_login_identity(&state, identity, req.group_id.as_deref(), req.totp_code.as_deref(), &login_bot.username).await;
    match result {
        Ok(response) => {
            if response.0.get("token").is_some() { login_security::record_success(&state, &ip).await?; }
            Ok(response)
        }
        Err(error) => {
            if matches!(error, AppError::Unauthorized(_)) { login_security::record_failure(&state, &ip).await?; }
            Err(error)
        }
    }
}

async fn telegram_login_identity(
    state: &AppState,
    identity: TelegramIdentity,
    group_id: Option<&str>,
    totp_code: Option<&str>,
    login_source: &str,
) -> AppResult<Json<Value>> {
    let existing = state.storage.get_user_by_telegram_id(identity.id).await?;
    if let Some(user) = existing.as_ref() {
        if !user.is_active { return Err(AppError::Forbidden("该后台账号已停用".into())); }
        if user.totp_enabled {
            let code = totp_code.unwrap_or("");
            if code.is_empty() { return Ok(Json(json!({ "ok": false, "require_2fa": true }))); }
            if !verify_totp(user.totp_secret.as_deref().unwrap_or(""), code, Utc::now().timestamp()) {
                return Err(AppError::Unauthorized("两步验证码不正确".into()));
            }
        }
    }

    let settings = state.storage.get_system_settings().await?;
    let mut user = existing;
    let mut pending_group_approval = false;
    if let Some(group_id) = group_id.filter(|id| !id.trim().is_empty()) {
        let group = state.storage.get_group(group_id).await?.filter(|g| g.is_active && !g.settings.removed_from_management)
            .ok_or_else(|| AppError::NotFound("指定群组不存在、未同步或已移除".into()))?;
        let existing_grants = match user.as_ref() {
            Some(user) => state.storage.list_group_access_grants(&user.id).await?,
            None => Vec::new(),
        };
        let privileged = user.as_ref().is_some_and(|u| u.role == "super_admin");
        if !privileged && !user.as_ref().is_some_and(|_| user_has_group_grant(&existing_grants, group_id)) {
            let group_bot = state.storage.get_bot(&group.bot_id).await?
                .filter(|bot| bot.is_active)
                .ok_or_else(|| AppError::Forbidden("该群使用的机器人当前不可用".into()))?;
            let tg = state.tg_client(&group_bot)?;
            let member = tg.get_chat_member(group.tg_chat_id, identity.id).await
                .map_err(|_| AppError::Forbidden("机器人无法确认您在该群中的管理身份；请确认机器人仍在群内并拥有管理员权限".into()))?;
            if member.user.id != identity.id || !matches!(member.status.as_str(), "creator" | "administrator") {
                return Err(AppError::Forbidden("只有该群的群主或管理员可以申请后台访问".into()));
            }
            let is_owner = member.status == "creator";
            let should_auto_grant = is_owner && !settings.telegram_owner_approval_required;
            user = Some(match user {
                Some(user) => user,
                None => find_or_create_telegram_user(&state, &identity).await?,
            });
            let user_ref = user.as_ref().ok_or_else(|| AppError::Internal("Telegram 用户账号创建失败".into()))?;
            if should_auto_grant {
                let now = Utc::now().timestamp();
                let grant = GroupAccessGrant {
                    group_id: group.id.clone(),
                    user_id: user_ref.id.clone(),
                    granted_by: format!("telegram_owner:{}", identity.id),
                    created_at: now,
                };
                let audit = AuditLog {
                    id: Uuid::new_v4().to_string(), user_id: Some(user_ref.id.clone()), username: user_ref.username.clone(),
                    action: "telegram.owner_auto_grant".into(), target_type: "group".into(), target_id: group.id.clone(),
                    detail: format!("Telegram verified group owner {} auto-granted access", identity.id), created_at: now,
                };
                state.storage.set_group_access_audited(&grant, true, &audit).await?;
            } else {
                let request = TelegramGroupAccessRequest {
                    group_id: group.id.clone(), tg_chat_id: group.tg_chat_id, telegram_id: identity.id,
                    telegram_username: identity.username.clone(), display_name: identity.display_name.clone(), status: "pending".into(),
                    requested_at: Utc::now().timestamp(), reviewed_by: None, reviewed_at: None,
                };
                state.storage.upsert_telegram_group_access_request(&request).await?;
                pending_group_approval = true;
            }
        }
    }

    if user.is_none() {
        return Ok(Json(json!({
            "ok": true,
            "needs_group": true,
            "message": "请从机器人私聊中的具体群组入口打开网页登录，以验证群管理身份。",
        })));
    }
    let user = match user { Some(user) => user, None => find_or_create_telegram_user(&state, &identity).await? };
    let grants = state.storage.list_group_access_grants(&user.id).await?;
    if user.role != "super_admin" && grants.is_empty() {
        return Ok(Json(json!({
            "ok": true,
            "approval_required": pending_group_approval,
            "pending_group_approval": pending_group_approval,
            "message": if pending_group_approval { "访问申请已提交，等待超级管理员审批。" } else { "当前账号尚未获得任何群组访问授权。" },
        })));
    }

    let token = issue_token(&state.app_secret, &user)?;
    let _ = state.storage.add_audit_log(&AuditLog {
        id: Uuid::new_v4().to_string(), user_id: Some(user.id.clone()), username: user.username.clone(), action: "auth.telegram_login".into(),
        target_type: "user".into(), target_id: user.id.clone(), detail: format!("Telegram login via {}", login_source), created_at: Utc::now().timestamp(),
    }).await;
    Ok(Json(json!({ "ok": true, "token": token, "user": user, "pending_group_approval": pending_group_approval })))
}

#[derive(Deserialize)]
pub struct TelegramTicketLoginReq {
    pub ticket: String,
    pub totp_code: Option<String>,
}

pub async fn telegram_ticket_login(
    State(state): State<AppState>, ClientIp(ip): ClientIp, Json(req): Json<TelegramTicketLoginReq>,
) -> AppResult<Json<Value>> {
    login_security::enforce_ip_access(&state, &ip).await?;
    if !state.storage.get_system_settings().await?.telegram_login_enabled {
        return Err(AppError::Forbidden("Telegram 网页登录当前已关闭".into()));
    }
    let now = Utc::now().timestamp();
    let Some(token_hash) = login_security::hash_telegram_login_ticket(&req.ticket) else {
        login_security::record_failure(&state, &ip).await?;
        return Err(AppError::Unauthorized("登录链接无效或已过期，请返回机器人重新获取".into()));
    };
    let Some(ticket) = state.storage.get_telegram_login_ticket(&token_hash, now).await? else {
        login_security::record_failure(&state, &ip).await?;
        return Err(AppError::Unauthorized("登录链接无效、已使用或已过期，请返回机器人重新获取".into()));
    };
    let Some(group) = state.storage.get_group(&ticket.group_id).await?.filter(|group| {
        group.bot_id == ticket.bot_id && group.is_active && !group.settings.removed_from_management
    }) else {
        login_security::record_failure(&state, &ip).await?;
        return Err(AppError::Unauthorized("该群已停止管理，请返回机器人重新获取登录链接".into()));
    };
    let Some(bot) = state.storage.get_bot(&ticket.bot_id).await?.filter(|bot| bot.is_active) else {
        login_security::record_failure(&state, &ip).await?;
        return Err(AppError::Unauthorized("该群管理机器人已停用".into()));
    };
    let tg = state.tg_client(&bot)?;
    let member = match tg.get_chat_member(group.tg_chat_id, ticket.telegram_id).await {
        Ok(member) if member.user.id == ticket.telegram_id && !member.user.is_bot && matches!(member.status.as_str(), "creator" | "administrator") => member,
        _ => {
            login_security::record_failure(&state, &ip).await?;
            return Err(AppError::Forbidden("登录链接所属 Telegram 账号已不是该群管理员".into()));
        }
    };
    let identity = TelegramIdentity {
        id: member.user.id,
        username: member.user.username.clone().unwrap_or_default(),
        display_name: member.user.display_name(),
    };
    if let Some(user) = state.storage.get_user_by_telegram_id(identity.id).await? {
        if user.totp_enabled {
            let code = req.totp_code.as_deref().unwrap_or("");
            if code.is_empty() { return Ok(Json(json!({"ok": false, "require_2fa": true, "ticket_login": true}))); }
            if !verify_totp(user.totp_secret.as_deref().unwrap_or(""), code, now) {
                login_security::record_failure(&state, &ip).await?;
                return Err(AppError::Unauthorized("两步验证码不正确".into()));
            }
        }
    }
    let Some(_consumed) = state.storage.consume_telegram_login_ticket(&token_hash, now).await? else {
        login_security::record_failure(&state, &ip).await?;
        return Err(AppError::Unauthorized("登录链接已使用，请返回机器人重新获取".into()));
    };
    let result = telegram_login_identity(&state, identity, Some(&ticket.group_id), req.totp_code.as_deref(), "Telegram 私聊群管理入口").await;
    match result {
        Ok(response) => {
            if response.0.get("token").is_some() { login_security::record_success(&state, &ip).await?; }
            Ok(response)
        }
        Err(error) => {
            if matches!(error, AppError::Unauthorized(_)) { login_security::record_failure(&state, &ip).await?; }
            Err(error)
        }
    }
}

#[derive(Deserialize)]
pub struct LinkTelegramReq {
    pub auth_data: Value,
    pub password: String,
    pub totp_code: Option<String>,
}

pub async fn link_telegram(State(state): State<AppState>, auth: AuthUser, Json(req): Json<LinkTelegramReq>) -> AppResult<Json<Value>> {
    let (login_bot, login_token) = telegram_login_bot(&state).await?;
    let identity = verify_telegram_login_data(&req.auth_data, &login_token, Utc::now().timestamp())?;
    let mut user = state.storage.get_user_by_id(&auth.0.sub).await?.ok_or_else(|| AppError::NotFound("User not found".into()))?;
    validate_account(&auth.0, &user)?;
    verify_sensitive_action(&user, &req.password, req.totp_code.as_deref())?;
    if user.telegram_id == Some(identity.id) {
        return Ok(Json(json!({ "ok": true, "token": issue_token(&state.app_secret, &user)?, "user": user })));
    }
    if user.telegram_id.is_some() {
        return Err(AppError::Conflict("当前后台账号已绑定其他 Telegram 用户，请先联系超级管理员解除绑定".into()));
    }
    if let Some(other) = state.storage.get_user_by_telegram_id(identity.id).await? {
        if other.id != user.id { return Err(AppError::Conflict("该 Telegram 账号已绑定到其他后台账号".into())); }
    }
    user.telegram_id = Some(identity.id);
    let expected_version = advance_account_version(&mut user);
    state.storage.update_user(&user, expected_version).await?;
    let _ = state.storage.add_audit_log(&AuditLog {
        id: Uuid::new_v4().to_string(), user_id: Some(user.id.clone()), username: user.username.clone(), action: "auth.telegram_link".into(),
        target_type: "user".into(), target_id: user.id.clone(), detail: format!("Linked Telegram identity {} using bot {}", identity.id, login_bot.username), created_at: Utc::now().timestamp(),
    }).await;
    let token = issue_token(&state.app_secret, &user)?;
    Ok(Json(json!({ "ok": true, "token": token, "user": user })))
}

pub async fn setup_status(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let count = state.storage.count_users().await?;
    Ok(Json(json!({
        "ok": true,
        "initialized": count > 0,
    })))
}

#[derive(Deserialize)]
pub struct SetupReq {
    pub username: String,
    pub password: String,
    pub captcha_id: Option<String>,
    pub captcha_answer: Option<String>,
}

pub async fn setup_admin(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<SetupReq>,
) -> AppResult<Json<Value>> {
    let current = login_security::enforce_ip_access(&state, &ip).await?;
    let settings = state.storage.get_system_settings().await?;
    login_security::require_captcha(&state, &ip, &settings.login_security, current.as_ref(), req.captcha_id.as_deref(), req.captcha_answer.as_deref()).await?;
    let count = state.storage.count_users().await?;
    if count > 0 {
        return Err(AppError::Conflict("System already initialized".into()));
    }
    if req.username.trim().len() < 3 || req.password.len() < 6 {
        return Err(AppError::BadRequest(
            "Username (>=3 chars) and password (>=6 chars) required".into(),
        ));
    }

    let now = Utc::now().timestamp();
    let user = User {
        id: Uuid::new_v4().to_string(),
        username: req.username.trim().to_string(),
        password_hash: hash_password(&req.password),
        role: "super_admin".to_string(),
        totp_secret: None,
        totp_enabled: false,
        telegram_id: None,
        is_active: true,
        created_at: now,
        updated_at: now,
    };
    state.storage.create_user(&user).await?;

    let token = issue_token(&state.app_secret, &user)?;
    Ok(Json(json!({
        "ok": true,
        "token": token,
        "user": user,
    })))
}

#[derive(Deserialize)]
pub struct LoginReq {
    pub username: String,
    pub password: String,
    pub totp_code: Option<String>,
    pub captcha_id: Option<String>,
    pub captcha_answer: Option<String>,
}

pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<LoginReq>,
) -> AppResult<Json<Value>> {
    let current = login_security::enforce_ip_access(&state, &ip).await?;
    let settings = state.storage.get_system_settings().await?;
    login_security::require_captcha(&state, &ip, &settings.login_security, current.as_ref(), req.captcha_id.as_deref(), req.captcha_answer.as_deref()).await?;
    let user = match state.storage.get_user_by_username(req.username.trim()).await? {
        Some(user) => user,
        None => {
            login_security::record_failure(&state, &ip).await?;
            return Err(AppError::Unauthorized("用户名或密码错误".into()));
        }
    };

    if !user.is_active {
        login_security::record_failure(&state, &ip).await?;
        return Err(AppError::Forbidden("Account is disabled".into()));
    }
    if !verify_password(&req.password, &user.password_hash) {
        login_security::record_failure(&state, &ip).await?;
        return Err(AppError::Unauthorized("用户名或密码错误".into()));
    }

    if user.totp_enabled {
        let code = req.totp_code.as_deref().unwrap_or("");
        if code.is_empty() {
            return Ok(Json(json!({
                "ok": false,
                "require_2fa": true,
                "error": "需要两步验证码 (TOTP 2FA)",
            })));
        }
        let secret = user.totp_secret.as_deref().unwrap_or("");
        if !verify_totp(secret, code, Utc::now().timestamp()) {
            login_security::record_failure(&state, &ip).await?;
            return Err(AppError::Unauthorized("Invalid 2FA code".into()));
        }
    }

    login_security::record_success(&state, &ip).await?;
    let token = issue_token(&state.app_secret, &user)?;
    let _ = state
        .storage
        .add_audit_log(&AuditLog {
            id: Uuid::new_v4().to_string(),
            user_id: Some(user.id.clone()),
            username: user.username.clone(),
            action: "auth.login".to_string(),
            target_type: "user".to_string(),
            target_id: user.id.clone(),
            detail: "WebUI login".to_string(),
            created_at: Utc::now().timestamp(),
        })
        .await;

    Ok(Json(json!({
        "ok": true,
        "token": token,
        "user": user,
    })))
}

pub async fn me(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Value>> {
    let user = state
        .storage
        .get_user_by_id(&auth.0.sub)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;
    Ok(Json(json!({ "ok": true, "user": user })))
}

#[derive(Deserialize)]
pub struct Setup2faReq {
    pub password: String,
}

pub async fn setup_2fa(State(state): State<AppState>, auth: AuthUser, Json(req): Json<Setup2faReq>) -> AppResult<Json<Value>> {
    let mut user = state
        .storage
        .get_user_by_id(&auth.0.sub)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    validate_account(&auth.0, &user)?;
    if user.totp_enabled {
        return Err(AppError::Conflict("Disable 2FA with your current code before setting it up again".into()));
    }
    if !verify_password(&req.password, &user.password_hash) {
        return Err(AppError::BadRequest("Current password is incorrect".into()));
    }

    let secret = generate_totp_secret();
    user.totp_secret = Some(secret.clone());
    let expected_version = advance_account_version(&mut user);
    state.storage.update_user(&user, expected_version).await?;
    let token = issue_token(&state.app_secret, &user)?;

    let otpauth = format!(
        "otpauth://totp/TegetBot:{}?secret={}&issuer=TegetBot",
        user.username, secret
    );
    Ok(Json(json!({
        "ok": true,
        "secret": secret,
        "otpauth_uri": otpauth,
        "token": token,
        "user": user,
    })))
}

#[derive(Deserialize)]
pub struct Toggle2faReq {
    pub code: String,
}

pub async fn enable_2fa(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<Toggle2faReq>,
) -> AppResult<Json<Value>> {
    let mut user = state
        .storage
        .get_user_by_id(&auth.0.sub)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    validate_account(&auth.0, &user)?;
    if user.totp_enabled {
        return Err(AppError::Conflict("2FA is already enabled".into()));
    }

    let secret = user
        .totp_secret
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Please initialize 2FA first".into()))?;

    if !verify_totp(secret, &req.code, Utc::now().timestamp()) {
        return Err(AppError::BadRequest("Invalid TOTP code".into()));
    }
    user.totp_enabled = true;
    let expected_version = advance_account_version(&mut user);
    state.storage.update_user(&user, expected_version).await?;
    let token = issue_token(&state.app_secret, &user)?;
    Ok(Json(json!({ "ok": true, "token": token, "user": user })))
}

#[derive(Deserialize)]
pub struct Disable2faReq {
    pub password: String,
    pub code: String,
}

pub async fn disable_2fa(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<Disable2faReq>,
) -> AppResult<Json<Value>> {
    let mut user = state
        .storage
        .get_user_by_id(&auth.0.sub)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;
    validate_account(&auth.0, &user)?;
    verify_sensitive_action(&user, &req.password, Some(&req.code))?;
    if !user.totp_enabled {
        return Err(AppError::Conflict("2FA is not enabled".into()));
    }
    user.totp_enabled = false;
    user.totp_secret = None;
    let expected_version = advance_account_version(&mut user);
    state.storage.update_user(&user, expected_version).await?;
    let token = issue_token(&state.app_secret, &user)?;
    Ok(Json(json!({ "ok": true, "token": token, "user": user })))
}

#[derive(Deserialize)]
pub struct ChangePasswordReq {
    pub old_password: String,
    pub new_password: String,
    pub totp_code: Option<String>,
}

fn verify_sensitive_action(user: &User, password: &str, totp_code: Option<&str>) -> AppResult<()> {
    verify_sensitive_action_at(user, password, totp_code, Utc::now().timestamp())
}

fn verify_sensitive_action_at(user: &User, password: &str, totp_code: Option<&str>, now: i64) -> AppResult<()> {
    if !verify_password(password, &user.password_hash) {
        return Err(AppError::BadRequest("Current password is incorrect".into()));
    }
    if user.totp_enabled {
        let secret = user.totp_secret.as_deref().filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::BadRequest("2FA secret is unavailable".into()))?;
        if !verify_totp(secret, totp_code.unwrap_or(""), now) {
            return Err(AppError::BadRequest("Invalid 2FA code".into()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod security_tests {
    use super::*;

    fn user() -> User {
        User {
            id: "u".into(), username: "alice".into(), password_hash: hash_password("correct"),
            role: "tenant_admin".into(), totp_secret: Some("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into()),
            totp_enabled: true, telegram_id: None, is_active: true, created_at: 0, updated_at: 42,
        }
    }

    #[test]
    fn sensitive_actions_require_both_password_and_current_totp() {
        let mut user = user();
        // RFC 6238 SHA-1 secret at t=59; six-digit HOTP is 287082.
        assert!(verify_sensitive_action_at(&user, "correct", Some("287082"), 59).is_ok());
        assert!(verify_sensitive_action_at(&user, "wrong", Some("287082"), 59).is_err());
        assert!(verify_sensitive_action_at(&user, "correct", Some("000000"), 59).is_err());
        assert!(verify_sensitive_action_at(&user, "correct", None, 59).is_err());
        user.totp_secret = None;
        assert!(verify_sensitive_action_at(&user, "correct", Some("287082"), 59).is_err());
    }

    #[test]
    fn account_version_advances_for_changes_within_same_second() {
        let mut user = user();
        let a = advance_account_version(&mut user);
        let b = advance_account_version(&mut user);
        assert!(b > a);
        assert!(user.updated_at > b);
    }
}

/// Use the existing update timestamp as a monotonically increasing account version.
pub(crate) fn advance_account_version(user: &mut User) -> i64 {
    let previous = user.updated_at;
    user.updated_at = Utc::now().timestamp().max(previous.saturating_add(1));
    previous
}

pub async fn change_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ChangePasswordReq>,
) -> AppResult<Json<Value>> {
    if req.new_password.len() < 6 {
        return Err(AppError::BadRequest("New password must be at least 6 chars".into()));
    }
    let mut user = state
        .storage
        .get_user_by_id(&auth.0.sub)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;
    validate_account(&auth.0, &user)?;
    verify_sensitive_action(&user, &req.old_password, req.totp_code.as_deref())?;
    user.password_hash = hash_password(&req.new_password);
    let expected_version = advance_account_version(&mut user);
    state.storage.update_user(&user, expected_version).await?;
    Ok(Json(json!({ "ok": true })))
}

fn issue_token(secret: &str, user: &User) -> AppResult<String> {
    let now = Utc::now().timestamp();
    sign_jwt(
        secret,
        &JwtClaims {
            sub: user.id.clone(),
            username: user.username.clone(),
            role: user.role.clone(),
            iat: now,
            exp: now + 7 * 86400, // 7 days
            account_version: Some(user.updated_at),
        },
    )
}
