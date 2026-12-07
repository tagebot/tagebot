//! Optional Telegram member tags. Reconciled outside message/points transactions.
use crate::{error::{AppError, AppResult}, models::{BotRecord, GroupRecord}, state::AppState, telegram::TelegramClient};
use chrono::Utc;
use serde_json::{json, Value};

pub async fn check_tag_permission(tg: &TelegramClient, group: &GroupRecord, bot: &BotRecord) -> AppResult<()> {
    let id = if bot.tg_bot_id > 0 { bot.tg_bot_id } else { tg.get_me().await?.id };
    let role = tg.get_chat_member(group.tg_chat_id, id).await?;
    if role.user.id != id || role.status != "administrator" || !role.can_manage_tags {
        return Err(AppError::Forbidden("机器人需要群管理员的“管理成员标签”权限".into()));
    }
    Ok(())
}

pub async fn sync_member(state: &AppState, group: &GroupRecord, bot: &BotRecord, uid: i64) -> AppResult<Value> {
    if !group.settings.telegram_level_tags_enabled || !group.is_active || group.settings.removed_from_management || !bot.is_active {
        return Err(AppError::BadRequest("请先启用并保存 Telegram 等级标签同步，且保持群组及机器人启用".into()));
    }
    let tg = state.tg_client(bot)?;
    check_tag_permission(&tg, group, bot).await?;
    sync_member_with_client(state, group, &tg, uid).await
}

async fn sync_member_with_client(state: &AppState, group: &GroupRecord, tg: &TelegramClient, uid: i64) -> AppResult<Value> {
    let role = tg.get_chat_member(group.tg_chat_id, uid).await?;
    if role.user.id != uid || role.user.is_bot || !(role.status == "member" || (role.status == "restricted" && role.is_member == Some(true))) {
        return Ok(json!({"status":"skipped","reason":"仅同步当前普通群成员，管理员头衔不变"}));
    }
    // Re-read settings and balance after network I/O: jobs never freeze old ranks.
    let current_group = state.storage.get_group(&group.id).await?.ok_or_else(||AppError::NotFound("群组不存在".into()))?;
    if !current_group.settings.telegram_level_tags_enabled || !current_group.is_active || current_group.bot_id != group.bot_id {
        return Ok(json!({"status":"skipped","reason":"同步已关闭或群组已变更"}));
    }
    let member = state.storage.get_member(&group.id, uid).await?.ok_or_else(||AppError::NotFound("成员不存在".into()))?;
    // Telegram has one member-tag slot. An assigned custom tag takes
    // precedence; configuration order is the deterministic tie-breaker.
    let custom=current_group.settings.custom_user_tags.iter().find(|tag|member.custom_tag_ids.contains(&tag.id));
    let tag=if let Some(custom)=custom {
        if custom.label.chars().count()>16 || custom.label.chars().any(|c|matches!(c as u32,0x1f000..=0x1faff | 0x2600..=0x27bf | 0xfe0f | 0x200d)) {
            return Err(AppError::BadRequest("优先自定义标签不符合 Telegram 要求：最多 16 字且不能含表情，请修改标签后重试".into()));
        }
        custom.label.clone()
    } else {current_group.settings.point_level(member.points).label};
    if role.tag.as_deref() == Some(&tag) { return Ok(json!({"status":"unchanged","tag":tag})); }
    if !tg.set_chat_member_tag(group.tg_chat_id, uid, &tag).await? {
        return Err(AppError::Telegram("Telegram 未确认成员标签更新".into()));
    }
    Ok(json!({"status":"updated","tag":tag}))
}

/// Durable keyset pagination covers every known member and every points source.
/// Two members per batch, no calls on the check-in/reward response path.
pub async fn run_batch(state: &AppState, payload: &Value) -> AppResult<()> {
    let gid = payload["group_id"].as_str().ok_or_else(||AppError::BadRequest("Missing level sync group".into()))?;
    let job_id = format!("level-tags:{gid}");
    let Some(group) = state.storage.get_group(gid).await? else { return state.storage.mark_job_done(&job_id).await; };
    let Some(bot) = state.storage.get_bot(&group.bot_id).await? else { return state.storage.mark_job_done(&job_id).await; };
    if !group.settings.telegram_level_tags_enabled || !group.is_active || group.settings.removed_from_management || !bot.is_active {
        // Keep the cursor durable so reactivating a bot does not strand tags.
        return state.storage.save_level_sync_job(gid,0,Utc::now().timestamp()+300,None).await;
    }
    let tg = state.tg_client(&bot)?;
    check_tag_permission(&tg,&group,&bot).await?;
    let after = payload["after_user_id"].as_i64().unwrap_or(0).max(0);
    let ids = state.storage.level_sync_member_ids(gid,after,2).await?;
    let mut last_error = None;
    for uid in &ids {
        if let Err(e) = sync_member_with_client(state,&group,&tg,*uid).await {
            // A missing member must not indefinitely block subsequent members.
            last_error = Some(e.to_string());
            tracing::warn!(group_id=gid, user_id=uid, error=%e, "Level tag sync failed");
        }
    }
    let (next,delay) = if ids.len()==2 { (*ids.last().unwrap(),10) } else { (0,300) };
    state.storage.save_level_sync_job(gid,next,Utc::now().timestamp()+delay,last_error.as_deref()).await
}
