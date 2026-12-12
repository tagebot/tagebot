use crate::api::middleware::AuthUser;
use crate::api::auth::advance_account_version;
use crate::crypto::hash_password;
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, GroupAccessGrant, SystemSettings, User};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

pub async fn list_group_grants(State(state): State<AppState>, auth: AuthUser, Path(user_id): Path<String>) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    state.storage.get_user_by_id(&user_id).await?.ok_or_else(|| AppError::NotFound("账号不存在".into()))?;
    let grants = state.storage.list_group_access_grants(&user_id).await?;
    Ok(Json(json!({"ok":true,"grants":grants})))
}

pub async fn list_telegram_group_access_requests(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let requests = state.storage.list_telegram_group_access_requests().await?;
    Ok(Json(json!({ "ok": true, "requests": requests })))
}

#[derive(Deserialize)]
pub struct ReviewTelegramGroupAccessReq {
    pub approved: bool,
}

pub async fn review_telegram_group_access_request(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, telegram_id)): Path<(String, i64)>,
    Json(req): Json<ReviewTelegramGroupAccessReq>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let group = state.storage.get_group(&group_id).await?.ok_or_else(|| AppError::NotFound("群组不存在".into()))?;
    if !group.is_active || group.settings.removed_from_management {
        return Err(AppError::BadRequest("群组已停用或从后台移除，不能审批访问".into()));
    }
    let request = state.storage.list_telegram_group_access_requests().await?.into_iter()
        .find(|r| r.group_id == group_id && r.telegram_id == telegram_id)
        .ok_or_else(|| AppError::NotFound("待审批申请不存在或已处理".into()))?;
    if request.tg_chat_id != group.tg_chat_id {
        return Err(AppError::Conflict("申请对应的 Telegram 群号已变化，请重新同步群组".into()));
    }
    let user = state.storage.get_user_by_telegram_id(telegram_id).await?;
    if req.approved {
        let user_ref = user.as_ref().ok_or_else(|| AppError::NotFound("Telegram 用户账号不存在，请让对方重新提交申请".into()))?;
        if !user_ref.is_active || user_ref.role == "super_admin" {
            return Err(AppError::BadRequest("该用户账号已停用或不适用于群级授权".into()));
        }
        let group_bot = state.storage.get_bot(&group.bot_id).await?.filter(|bot| bot.is_active)
            .ok_or_else(|| AppError::BadRequest("群组机器人当前不可用，无法复核 Telegram 管理身份".into()))?;
        let tg = state.tg_client(&group_bot)?;
        let member = tg.get_chat_member(group.tg_chat_id, telegram_id).await
            .map_err(|_| AppError::Forbidden("机器人无法复核申请人的群管理员身份；请确认机器人仍在群内并具备管理员权限".into()))?;
        if member.user.id != telegram_id || !matches!(member.status.as_str(), "creator" | "administrator") {
            return Err(AppError::Forbidden("申请人当前已不是该群管理员，不能批准访问".into()));
        }
    }
    let username = user.as_ref().map(|u| u.username.as_str()).unwrap_or("deleted Telegram user");
    let now = Utc::now().timestamp();
    let grant = if req.approved {
        let user = user.as_ref().ok_or_else(|| AppError::NotFound("Telegram 用户账号不存在，请让对方重新提交申请".into()))?;
        Some(GroupAccessGrant { group_id: group_id.clone(), user_id: user.id.clone(), granted_by: auth.0.sub.clone(), created_at: now })
    } else { None };
    let decision = if req.approved { "approved" } else { "rejected" };
    let audit = AuditLog {
        id: Uuid::new_v4().to_string(), user_id: Some(auth.0.sub.clone()), username: auth.0.username.clone(),
        action: format!("telegram.group_access.{decision}"), target_type: "group".into(), target_id: group_id.clone(),
        detail: format!("{decision} Telegram group access for user {username} ({telegram_id})"), created_at: now,
    };
    let changed = state.storage.review_telegram_group_access_request(
        &group_id, telegram_id, req.approved, &auth.0.sub, now, grant.as_ref(), &audit,
    ).await?;
    if !changed { return Err(AppError::Conflict("申请已被其他管理员处理，请刷新列表".into())); }
    Ok(Json(json!({ "ok": true, "approved": req.approved })))
}

pub async fn grant_group(State(state): State<AppState>, auth: AuthUser, Path((user_id, group_id)): Path<(String, String)>) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let user = state.storage.get_user_by_id(&user_id).await?.ok_or_else(|| AppError::NotFound("账号不存在".into()))?;
    if user.role == "super_admin" { return Err(AppError::BadRequest("超级管理员已有全局权限".into())); }
    let group = state.storage.get_group(&group_id).await?.ok_or_else(|| AppError::NotFound("群组不存在".into()))?;
    if group.settings.removed_from_management || state.storage.get_bot(&group.bot_id).await?.is_none() {
        return Err(AppError::BadRequest("群组已移除或机器人不存在".into()));
    }
    let now = Utc::now().timestamp();
    let grant = GroupAccessGrant { group_id: group_id.clone(), user_id: user_id.clone(), granted_by: auth.0.sub.clone(), created_at: now };
    let audit = AuditLog { id: Uuid::new_v4().to_string(), user_id: Some(auth.0.sub), username: auth.0.username, action: "group.grant".into(), target_type: "group".into(), target_id: group_id, detail: format!("Granted group access to user {}",user_id), created_at: now };
    state.storage.set_group_access_audited(&grant, true, &audit).await?;
    Ok(Json(json!({"ok":true})))
}

pub async fn revoke_group(State(state): State<AppState>, auth: AuthUser, Path((user_id, group_id)): Path<(String, String)>) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let now = Utc::now().timestamp();
    let grant = GroupAccessGrant { group_id: group_id.clone(), user_id: user_id.clone(), granted_by: auth.0.sub.clone(), created_at: now };
    let audit = AuditLog { id: Uuid::new_v4().to_string(), user_id: Some(auth.0.sub), username: auth.0.username, action: "group.revoke".into(), target_type: "group".into(), target_id: group_id, detail: format!("Revoked group access for user {}",user_id), created_at: now };
    state.storage.set_group_access_audited(&grant, false, &audit).await?;
    Ok(Json(json!({"ok":true})))
}

pub async fn dashboard_stats(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Value>> {
    let mut stats = state.storage.get_dashboard_stats(auth.owner_scope()).await?;
    stats.total_groups = state.storage.list_groups(None, auth.owner_scope()).await?
        .iter().filter(|g| !g.settings.removed_from_management).count() as i64;
    Ok(Json(json!({ "ok": true, "stats": stats })))
}

pub async fn list_users(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Value>> {
    if !auth.is_super_admin() {
        return Err(AppError::Forbidden("Super admin required".into()));
    }
    let users = state.storage.list_users().await?;
    Ok(Json(json!({ "ok": true, "users": users })))
}

#[derive(Deserialize)]
pub struct CreateUserReq {
    pub username: String,
    pub password: String,
    #[serde(default = "default_role")]
    pub role: String,
    pub telegram_id: Option<i64>,
}

fn default_role() -> String {
    "tenant_admin".into()
}

pub async fn create_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateUserReq>,
) -> AppResult<Json<Value>> {
    if !auth.is_super_admin() {
        return Err(AppError::Forbidden("Super admin required".into()));
    }
    if req.username.trim().len() < 3 || req.password.len() < 6 {
        return Err(AppError::BadRequest("Invalid username or password".into()));
    }
    if !matches!(req.role.as_str(), "super_admin" | "tenant_admin" | "group_mod") {
        return Err(AppError::BadRequest("无效的账号角色".into()));
    }
    if state
        .storage
        .get_user_by_username(req.username.trim())
        .await?
        .is_some()
    {
        return Err(AppError::Conflict("Username already exists".into()));
    }

    let now = Utc::now().timestamp();
    let user = User {
        id: Uuid::new_v4().to_string(),
        username: req.username.trim().to_string(),
        password_hash: hash_password(&req.password),
        role: req.role,
        totp_secret: None,
        totp_enabled: false,
        telegram_id: req.telegram_id,
        is_active: true,
        created_at: now,
        updated_at: now,
    };
    state.storage.create_user(&user).await?;

    let _ = state
        .storage
        .add_audit_log(&AuditLog {
            id: Uuid::new_v4().to_string(),
            user_id: Some(auth.0.sub),
            username: auth.0.username,
            action: "user.create".into(),
            target_type: "user".into(),
            target_id: user.id.clone(),
            detail: format!("Created user {} ({})", user.username, user.role),
            created_at: now,
        })
        .await;

    Ok(Json(json!({ "ok": true, "user": user })))
}

#[derive(Deserialize)]
pub struct UpdateUserReq {
    pub role: Option<String>,
    pub is_active: Option<bool>,
    pub password: Option<String>,
}

pub async fn update_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateUserReq>,
) -> AppResult<Json<Value>> {
    if !auth.is_super_admin() {
        return Err(AppError::Forbidden("Super admin required".into()));
    }
    let mut user = state
        .storage
        .get_user_by_id(&id)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;
    if let Some(role) = req.role {
        if !matches!(role.as_str(), "super_admin" | "tenant_admin" | "group_mod") {
            return Err(AppError::BadRequest("无效的账号角色".into()));
        }
        user.role = role;
    }
    if let Some(active) = req.is_active {
        user.is_active = active;
    }
    if let Some(pw) = req.password {
        if pw.len() >= 6 {
            user.password_hash = hash_password(&pw);
        }
    }
    let expected_version = advance_account_version(&mut user);
    state.storage.update_user(&user, expected_version).await?;
    Ok(Json(json!({ "ok": true, "user": user })))
}

pub async fn delete_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    if !auth.is_super_admin() {
        return Err(AppError::Forbidden("Super admin required".into()));
    }
    if id == auth.0.sub {
        return Err(AppError::BadRequest("Cannot delete yourself".into()));
    }
    state.storage.delete_user(&id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn list_audit_logs(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let logs = state.storage.list_audit_logs(100).await?;
    Ok(Json(json!({ "ok": true, "logs": logs })))
}

pub async fn get_system_settings(
    State(state): State<AppState>,
    _auth: AuthUser,
) -> AppResult<Json<Value>> {
    let settings = state.storage.get_system_settings().await?;
    Ok(Json(json!({ "ok": true, "settings": settings })))
}

pub async fn update_system_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(settings): Json<SystemSettings>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let login_security = &settings.login_security;
    if !(0..=20).contains(&login_security.captcha_after_failures)
        || !(1..=20).contains(&login_security.max_failed_attempts)
        || !(1..=1440).contains(&login_security.failure_window_minutes)
        || !(1..=10080).contains(&login_security.ban_duration_minutes)
        || !(5..=1440).contains(&login_security.telegram_link_ttl_minutes)
    {
        return Err(AppError::BadRequest("登录安全配置无效：验证码触发次数应为 0–20，失败次数为 1–20，统计窗口为 1–1440 分钟，封禁时长为 1–10080 分钟，Telegram 登录链接有效期为 5–1440 分钟".into()));
    }
    if settings.telegram_login_enabled {
        let bot_id = settings.telegram_login_bot_id.as_deref().filter(|id| !id.trim().is_empty())
            .ok_or_else(|| AppError::BadRequest("开启 Telegram 登录前请先选择登录机器人".into()))?;
        let bot = state.storage.get_bot(bot_id).await?.filter(|bot| bot.is_active && bot.tg_bot_id > 0 && !bot.username.trim().is_empty())
            .ok_or_else(|| AppError::BadRequest("登录机器人必须有效、已同步 Telegram 身份且处于启用状态".into()))?;
        let _ = bot;
    }
    state.storage.save_system_settings(&settings).await?;
    let _ = state
        .storage
        .add_audit_log(&AuditLog {
            id: Uuid::new_v4().to_string(),
            user_id: Some(auth.0.sub),
            username: auth.0.username,
            action: "system.settings.update".into(),
            target_type: "system".into(),
            target_id: "global".into(),
            detail: format!(
                "Updated global settings (site_name={}, telegram_login_enabled={}, telegram_owner_approval_required={})",
                settings.site_name,
                settings.telegram_login_enabled,
                settings.telegram_owner_approval_required,
            ),
            created_at: Utc::now().timestamp(),
        })
        .await;
    Ok(Json(json!({ "ok": true, "settings": settings })))
}
