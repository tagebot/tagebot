use crate::api::middleware::{ensure_bot_access, AuthUser};
use crate::engine::sync_group_membership;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::{Path, State}, Json};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct SyncGroupReq {
    // Keep the value as a string across the JavaScript boundary, then check it.
    pub chat_id: String,
}

/// Recover a group whose membership update was missed. Telegram cannot list
/// every group for a bot, so the operator supplies the numeric chat ID.
pub async fn sync_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(bot_id): Path<String>,
    Json(req): Json<SyncGroupReq>,
) -> AppResult<Json<Value>> {
    let bot = ensure_bot_access(&state, &auth, &bot_id).await?;
    if !bot.is_active {
        return Err(AppError::BadRequest("请先启用机器人".into()));
    }
    let chat_id = req.chat_id.trim().parse::<i64>()
        .map_err(|_| AppError::BadRequest("请输入有效的群组数字 ID".into()))?;
    if chat_id >= 0 {
        return Err(AppError::BadRequest("群组 ID 必须是负数".into()));
    }
    let tg = state.tg_client(&bot)?;
    let me = tg.get_me().await?;
    if !me.is_bot || me.id <= 0 || (bot.tg_bot_id != 0 && bot.tg_bot_id != me.id) {
        return Err(AppError::Conflict("机器人身份与保存的资料不一致，请检查 Token".into()));
    }
    let chat = tg.get_chat(chat_id).await?;
    if chat.id != chat_id || !matches!(chat.chat_type.as_str(), "group" | "supergroup" | "channel") {
        return Err(AppError::BadRequest("该 ID 不是此机器人可访问的群组或频道".into()));
    }
    let membership = tg.get_chat_member(chat_id, me.id).await?;
    let present = matches!(membership.status.as_str(), "creator" | "administrator" | "member")
        || (membership.status == "restricted" && membership.is_member == Some(true));
    if membership.user.id != me.id || !present {
        return Err(AppError::Forbidden("机器人不在该群组中，无法同步".into()));
    }
    let mut group = sync_group_membership(&state, &bot, &chat, true).await?
        .ok_or_else(|| AppError::Storage("同步群组后无法读取记录".into()))?;
    if group.settings.removed_from_management {
        if !state.storage.set_group_removed(&bot.id, &group.id, false).await? {
            return Err(AppError::Conflict("群组或频道状态已变化，请重试".into()));
        }
        group.settings.removed_from_management = false;
    }
    Ok(Json(json!({"ok": true, "group": crate::api::groups::redact_group(group)})))
}
