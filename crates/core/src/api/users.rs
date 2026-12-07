use crate::api::middleware::AuthUser;
use crate::api::auth::advance_account_version;
use crate::crypto::hash_password;
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, SystemSettings, User};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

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
            detail: format!("Updated global settings (site_name={})", settings.site_name),
            created_at: Utc::now().timestamp(),
        })
        .await;
    Ok(Json(json!({ "ok": true, "settings": settings })))
}
