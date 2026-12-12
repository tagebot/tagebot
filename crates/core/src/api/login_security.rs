use crate::api::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::models::{LoginCaptchaChallenge, LoginIpSecurityState, LoginSecuritySettings};
use crate::state::AppState;
use axum::{
    async_trait,
    extract::{FromRequestParts, State},
    http::request::Parts,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ClientIp(pub String);

fn parse_ip(value: &str) -> Option<String> {
    value.trim().parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

#[async_trait]
impl<S> FromRequestParts<S> for ClientIp
where
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        if let Some(ip) = parts.extensions.get::<ClientIp>() {
            return Ok(ip.clone());
        }
        #[cfg(target_arch = "wasm32")]
        {
            // Worker requests have no TCP peer address; trust only Cloudflare's
            // edge-normalized header, never client-provided X-Forwarded-For.
            let ip = parts.headers.get("cf-connecting-ip")
                .and_then(|value| value.to_str().ok()).and_then(parse_ip)
                .unwrap_or_else(|| "unknown".into());
            return Ok(Self(ip));
        }
        #[cfg(not(target_arch = "wasm32"))]
        { Ok(Self("unknown".into())) }
    }
}

fn active_block(state: Option<&LoginIpSecurityState>, now: i64) -> Option<u64> {
    let state = state?;
    if state.manual_block {
        Some(24 * 60 * 60)
    } else if state.blocked_until > now {
        Some((state.blocked_until - now) as u64)
    } else {
        None
    }
}

pub async fn enforce_ip_access(state: &AppState, ip: &str) -> AppResult<Option<LoginIpSecurityState>> {
    let current = state.storage.get_login_ip_security(ip).await?;
    if let Some(retry_after) = active_block(current.as_ref(), Utc::now().timestamp()) {
        return Err(AppError::RateLimited(
            if current.as_ref().is_some_and(|item| item.manual_block) {
                "此 IP 已被管理员封禁".into()
            } else {
                "登录尝试过多，请稍后再试".into()
            },
            retry_after,
        ));
    }
    Ok(current)
}

fn captcha_is_required(config: &LoginSecuritySettings, current: Option<&LoginIpSecurityState>) -> bool {
    config.captcha_enabled
        && current.map(|item| item.failure_count).unwrap_or(0) >= config.captcha_after_failures
}

fn answer_hash(secret: &str, challenge_id: &str, answer: &str) -> String {
    let digest = Sha256::digest(format!("{secret}:{challenge_id}:{}", answer.trim()).as_bytes());
    hex::encode(digest)
}

async fn issue_challenge(state: &AppState, ip: &str, now: i64) -> AppResult<Value> {
    let left = 2 + (rand::random::<u32>() % 11) as i64;
    let right = 1 + (rand::random::<u32>() % 9) as i64;
    let (a, operator, b, answer) = if rand::random::<bool>() && left >= right {
        (left, "−", right, left - right)
    } else {
        (left, "+", right, left + right)
    };
    let challenge_id = Uuid::new_v4().to_string();
    let question = format!("{a} {operator} {b} = ?");
    let challenge = LoginCaptchaChallenge {
        id: challenge_id.clone(),
        ip_address: ip.to_string(),
        answer_hash: answer_hash(&state.app_secret, &challenge_id, &answer.to_string()),
        question: question.clone(),
        expires_at: now + 300,
    };
    state.storage.create_login_captcha(&challenge).await?;
    Ok(json!({"id": challenge_id, "question": question, "expires_at": challenge.expires_at}))
}

pub async fn security_status(State(state): State<AppState>, ClientIp(ip): ClientIp) -> AppResult<Json<Value>> {
    let now = Utc::now().timestamp();
    let current = state.storage.get_login_ip_security(&ip).await?;
    let blocked_for = active_block(current.as_ref(), now);
    let config = state.storage.get_system_settings().await?.login_security;
    let captcha_required = blocked_for.is_none() && captcha_is_required(&config, current.as_ref());
    let captcha = if captcha_required {
        match state.storage.get_active_login_captcha(&ip, now).await? {
            Some(challenge) => Some(json!({"id": challenge.id, "question": challenge.question, "expires_at": challenge.expires_at})),
            None => Some(issue_challenge(&state, &ip, now).await?),
        }
    } else { None };
    Ok(Json(json!({
        "ok": true,
        "captcha_required": captcha_required,
        "captcha": captcha,
        "blocked": blocked_for.is_some(),
        "retry_after_seconds": blocked_for,
    })))
}

pub async fn record_failure(state: &AppState, ip: &str) -> AppResult<LoginIpSecurityState> {
    let config = state.storage.get_system_settings().await?.login_security;
    let now = Utc::now().timestamp();
    state.storage.record_login_ip_failure(
        ip,
        now,
        config.failure_window_minutes.saturating_mul(60),
        config.max_failed_attempts,
        config.ban_duration_minutes.saturating_mul(60),
    ).await
}

pub async fn record_success(state: &AppState, ip: &str) -> AppResult<()> {
    state.storage.clear_login_ip_failures(ip, Utc::now().timestamp()).await
}

pub fn hash_telegram_login_ticket(token: &str) -> Option<String> {
    if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(hex::encode(Sha256::digest(token.as_bytes())))
}

pub async fn require_captcha(
    state: &AppState,
    ip: &str,
    config: &LoginSecuritySettings,
    current: Option<&LoginIpSecurityState>,
    challenge_id: Option<&str>,
    answer: Option<&str>,
) -> AppResult<()> {
    if !captcha_is_required(config, current) {
        return Ok(());
    }
    let now = Utc::now().timestamp();
    let valid_shape = challenge_id.is_some_and(|id| !id.is_empty() && id.len() <= 64)
        && answer.is_some_and(|value| !value.trim().is_empty() && value.trim().len() <= 12);
    let valid = if valid_shape {
        let id = challenge_id.unwrap_or_default();
        let hash = answer_hash(&state.app_secret, id, answer.unwrap_or_default());
        state.storage.consume_login_captcha(id, ip, &hash, now).await?
    } else { false };
    if !valid {
        record_failure(state, ip).await?;
        return Err(AppError::Unauthorized("请完成正确且未过期的安全验证".into()));
    }
    Ok(())
}

pub async fn list_blocked_ips(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let entries = state.storage.list_login_ip_security(200).await?;
    Ok(Json(json!({"ok": true, "ips": entries, "now": Utc::now().timestamp()})))
}

#[derive(Deserialize)]
pub struct IpBlockRequest {
    pub ip_address: String,
    pub blocked: bool,
    #[serde(default)]
    pub reason: String,
}

pub async fn set_ip_block(
    State(state): State<AppState>, auth: AuthUser, Json(request): Json<IpBlockRequest>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let ip = parse_ip(&request.ip_address).ok_or_else(|| AppError::BadRequest("请输入有效的 IPv4 或 IPv6 地址".into()))?;
    let reason = request.reason.trim();
    if reason.len() > 250 {
        return Err(AppError::BadRequest("封禁原因不能超过 250 个字符".into()));
    }
    state.storage.set_login_ip_block(&ip, request.blocked, reason, Utc::now().timestamp()).await?;
    let _ = state.storage.add_audit_log(&crate::models::AuditLog {
        id: Uuid::new_v4().to_string(), user_id: Some(auth.0.sub), username: auth.0.username,
        action: if request.blocked { "security.login_ip.block" } else { "security.login_ip.unblock" }.into(),
        target_type: "ip_address".into(), target_id: ip,
        detail: if request.blocked { format!("Manually blocked login IP: {}", reason) } else { "Manually unblocked login IP".into() },
        created_at: Utc::now().timestamp(),
    }).await;
    Ok(Json(json!({"ok": true})))
}
