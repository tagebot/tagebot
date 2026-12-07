use crate::crypto::{verify_jwt, JwtClaims};
use crate::error::{AppError, AppResult};
use crate::models::{BotRecord, GroupRecord, Lottery};
use crate::models::User;
use crate::state::AppState;
use axum::{
    async_trait,
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use chrono::Utc;

#[derive(Debug, Clone)]
pub struct AuthUser(pub JwtClaims);

pub(crate) fn validate_account(claims: &JwtClaims, user: &User) -> AppResult<()> {
    if !user.is_active
        || claims.account_version != Some(user.updated_at)
        || claims.username != user.username
        || claims.role != user.role
    {
        return Err(AppError::Unauthorized("Session expired; please sign in again".into()));
    }
    Ok(())
}

impl AuthUser {
    pub fn is_super_admin(&self) -> bool {
        self.0.role == "super_admin"
    }

    pub fn owner_scope(&self) -> Option<&str> {
        if self.is_super_admin() {
            None
        } else {
            Some(&self.0.sub)
        }
    }

    pub fn require_super_admin(&self) -> AppResult<()> {
        if self.is_super_admin() {
            Ok(())
        } else {
            Err(AppError::Forbidden("仅超级管理员可访问此功能".into()))
        }
    }
}

pub async fn ensure_bot_access(
    state: &AppState,
    auth: &AuthUser,
    bot_id: &str,
) -> AppResult<BotRecord> {
    auth.require_super_admin()?;
    let bot = state
        .storage
        .get_bot(bot_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    Ok(bot)
}

pub async fn ensure_group_access(
    state: &AppState,
    auth: &AuthUser,
    group_id: &str,
) -> AppResult<(GroupRecord, BotRecord)> {
    let group = state
        .storage
        .get_group(group_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Group not found".into()))?;
    if !auth.is_super_admin() && !state.storage.list_group_access_grants(&auth.0.sub).await?.iter().any(|grant| grant.group_id == group.id) {
        return Err(AppError::Forbidden("未获得此群组的管理授权".into()));
    }
    let bot = state.storage.get_bot(&group.bot_id).await?.ok_or_else(|| AppError::NotFound("Bot not found".into()))?;
    if group.settings.removed_from_management {
        return Err(AppError::NotFound("群组或频道已从后台移除，请先按 ID 重新同步".into()));
    }
    Ok((group, bot))
}

pub async fn ensure_lottery_access(
    state: &AppState,
    auth: &AuthUser,
    lottery_id: &str,
) -> AppResult<Lottery> {
    let lottery = state
        .storage
        .get_lottery(lottery_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Lottery not found".into()))?;
    let (_, bot) = ensure_group_access(state, auth, &lottery.group_id).await?;
    if lottery.bot_id != bot.id { return Err(AppError::Conflict("抽奖与群组机器人不匹配".into())); }
    Ok(lottery)
}

#[async_trait]
impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::Unauthorized("Missing Authorization header".into()))?;

        let token = header
            .strip_prefix("Bearer ")
            .or_else(|| header.strip_prefix("bearer "))
            .ok_or_else(|| AppError::Unauthorized("Invalid Authorization format".into()))?;

        let claims = verify_jwt(&state.app_secret, token, Utc::now().timestamp())?;
        let user = state.storage.get_user_by_id(&claims.sub).await?
            .ok_or_else(|| AppError::Unauthorized("Session expired; please sign in again".into()))?;
        validate_account(&claims, &user)?;
        Ok(AuthUser(claims))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_are_revoked_for_changed_or_disabled_accounts() {
        let mut user = User {
            id: "u".into(), username: "alice".into(), password_hash: "hash".into(),
            role: "super_admin".into(), totp_secret: None, totp_enabled: false,
            telegram_id: None, is_active: true, created_at: 1, updated_at: 2,
        };
        let mut claims = JwtClaims {
            sub: "u".into(), username: "alice".into(), role: "super_admin".into(),
            iat: 1, exp: i64::MAX, account_version: Some(2),
        };
        assert!(validate_account(&claims, &user).is_ok());
        claims.account_version = None; // Tokens issued before account versions existed.
        assert!(validate_account(&claims, &user).is_err());
        claims.account_version = Some(2);
        user.is_active = false;
        assert!(validate_account(&claims, &user).is_err());
        user.is_active = true;
        user.role = "tenant_admin".into();
        assert!(validate_account(&claims, &user).is_err());
        user.role = "super_admin".into();
        user.updated_at += 1; // Covers password changes, disabling then re-enabling, and 2FA changes.
        assert!(validate_account(&claims, &user).is_err());
    }
}
