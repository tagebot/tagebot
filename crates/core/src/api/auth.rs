use crate::api::middleware::{validate_account, AuthUser};
use crate::crypto::{
    generate_totp_secret, hash_password, sign_jwt, verify_password, verify_totp, JwtClaims,
};
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, User};
use crate::state::AppState;
use axum::{extract::State, Json};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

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
}

pub async fn setup_admin(
    State(state): State<AppState>,
    Json(req): Json<SetupReq>,
) -> AppResult<Json<Value>> {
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
}

pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginReq>,
) -> AppResult<Json<Value>> {
    let user = state
        .storage
        .get_user_by_username(req.username.trim())
        .await?
        .ok_or_else(|| AppError::Unauthorized("Invalid username or password".into()))?;

    if !user.is_active {
        return Err(AppError::Forbidden("Account is disabled".into()));
    }
    if !verify_password(&req.password, &user.password_hash) {
        return Err(AppError::Unauthorized("Invalid username or password".into()));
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
            return Err(AppError::Unauthorized("Invalid 2FA code".into()));
        }
    }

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
        "otpauth://totp/TeleOps:{}?secret={}&issuer=TeleOps",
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
