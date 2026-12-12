use crate::engine::moderation::is_group_admin;
use crate::error::AppResult;
use crate::models::{BotRecord, GroupRecord, InviteLinkRecord, ReferralLog};
use crate::state::AppState;
use crate::telegram::{
    escape_html, CallbackQuery, ChatJoinRequest, CopyTextButton, InlineKeyboardButton, InlineKeyboardMarkup, Message,
    TelegramClient, User as TgUser,
};
use chrono::Utc;
use uuid::Uuid;

/// Normalize Telegram ban duration per Bot API spec:
/// <30s or >366 days is treated as permanent (None).
pub fn normalize_tg_until_date(now: i64, duration_secs: Option<i64>) -> Option<i64> {
    let secs = duration_secs?;
    if secs < 30 || secs > 366 * 86400 {
        None
    } else {
        Some(now + secs)
    }
}

/// A member asks in the bot's private chat for a tracked invite link. Check
/// current Telegram membership so quiet members do not need a message profile.
pub async fn handle_private_invite_request(
    state: &AppState, bot: &BotRecord, tg: &TelegramClient, sender: &TgUser,
) -> AppResult<()> {
    if sender.is_bot || sender.id <= 0 {
        return Ok(());
    }
    let groups = state.storage.list_groups(Some(&bot.id), None).await?;
    let mut eligible = Vec::new();
    for group in groups {
        if group.bot_id != bot.id || !group.is_active || group.settings.removed_from_management
            || !group.settings.referral_enabled || group.id.as_bytes().len() > 51 {
            continue;
        }
        let has_profile = state.storage.get_member(&group.id, sender.id).await?.is_some();
        if is_current_group_member(tg, group.tg_chat_id, sender.id, has_profile).await {
            eligible.push(group);
        }
    }
    match eligible.len() {
        0 => {
            let _ = tg.send_message(sender.id,
                "目前没有找到你已加入且已开启邀请奖励的群组。请确认你仍在目标群组，并确认机器人可以查询群成员状态后重试。",
                None, None, None, None).await;
        }
        1 => deliver_private_invite(state, bot, tg, &eligible[0], sender).await?,
        _ => {
            let rows = eligible.into_iter().map(|group| vec![InlineKeyboardButton {
                text: group.title.chars().take(48).collect(),
                callback_data: Some(format!("invite:group:{}", group.id)),
                url: None,
                copy_text: None,
            }]).collect();
            let _ = tg.send_message(sender.id, "请选择要生成专属邀请链接的群组：", None,
                Some(InlineKeyboardMarkup { inline_keyboard: rows }), None, None).await;
        }
    }
    Ok(())
}

pub async fn handle_private_invite_callback(
    state: &AppState, bot: &BotRecord, tg: &TelegramClient, cb: &CallbackQuery, group_id: &str,
) -> AppResult<()> {
    let Some(message) = cb.message.as_ref() else {
        let _ = tg.answer_callback_query(&cb.id, Some("请在机器人私聊中选择群组"), true).await;
        return Ok(());
    };
    if message.chat.chat_type != "private" || message.chat.id != cb.from.id || cb.from.is_bot || cb.from.id <= 0 {
        let _ = tg.answer_callback_query(&cb.id, Some("请在机器人私聊中选择群组"), true).await;
        return Ok(());
    }
    let Some(group) = state.storage.get_group(group_id).await? else {
        let _ = tg.answer_callback_query(&cb.id, Some("群组已不存在，请重新发送“邀请”"), true).await;
        return Ok(());
    };
    if group.bot_id != bot.id || !group.is_active || group.settings.removed_from_management
        || !group.settings.referral_enabled {
        let _ = tg.answer_callback_query(&cb.id, Some("你当前不能为该群组生成邀请链接"), true).await;
        return Ok(());
    }
    let has_profile = state.storage.get_member(group_id, cb.from.id).await?.is_some();
    if !is_current_group_member(tg, group.tg_chat_id, cb.from.id, has_profile).await {
        let _ = tg.answer_callback_query(&cb.id, Some("请确认你仍是该群成员，然后重新发送“邀请”"), true).await;
        return Ok(());
    }
    let _ = tg.answer_callback_query(&cb.id, Some("正在生成邀请链接…"), false).await;
    deliver_private_invite(state, bot, tg, &group, &cb.from).await
}

async fn is_current_group_member(tg: &TelegramClient, chat_id: i64, user_id: i64, has_profile: bool) -> bool {
    match tg.get_chat_member(chat_id, user_id).await {
        Ok(member) => match member.status.as_str() {
            "creator" | "administrator" | "member" => true,
            "restricted" => member.is_member.unwrap_or(false),
            _ => false,
        },
        Err(error) => {
            tracing::debug!(chat_id, user_id, error=%error, "Could not confirm Telegram membership for private invite request");
            has_profile
        }
    }
}

async fn deliver_private_invite(
    state: &AppState, bot: &BotRecord, tg: &TelegramClient, group: &GroupRecord, sender: &TgUser,
) -> AppResult<()> {
    let existing = state.storage.get_user_invite_link(&group.id, sender.id).await?;
    let (invite_url, uses_count) = if let Some(existing) = existing {
        (existing.invite_url, existing.uses_count)
    } else {
        let link_name = format!("TegetBot:{}", sender.id);
        match tg.create_chat_invite_link(group.tg_chat_id, Some(&link_name), group.settings.invite_require_approval).await {
            Ok(created) => {
                let rec = InviteLinkRecord {
                    id: Uuid::new_v4().to_string(), group_id: group.id.clone(), creator_tg_id: sender.id,
                    creator_name: sender.display_name(), invite_url: created.invite_link, name: link_name,
                    creates_join_request: created.creates_join_request, uses_count: 0, is_revoked: false,
                    created_at: Utc::now().timestamp(),
                };
                state.storage.create_invite_link(&rec).await?;
                let saved = state.storage.get_user_invite_link(&group.id, sender.id).await?.unwrap_or(rec);
                (saved.invite_url, saved.uses_count)
            }
            Err(error) => {
                tracing::warn!(group_id=%group.id, user_id=sender.id, error=%error, "Native invite link unavailable; using bot deep link fallback");
                if bot.username.trim().is_empty() {
                    let _ = tg.send_message(sender.id,
                        "机器人暂时无法创建 Telegram 邀请链接。请联系群管理员确认机器人拥有“邀请用户”权限。",
                        None, None, None, None).await;
                    return Ok(());
                }
                (format!("https://t.me/{}?start=ref_{}_{}", bot.username.trim_start_matches('@'), group.id, sender.id), 0)
            }
        }
    };
    let markup = InlineKeyboardMarkup { inline_keyboard: vec![vec![InlineKeyboardButton {
        text: "📋 点击复制邀请链接".into(), callback_data: None, url: None,
        copy_text: Some(CopyTextButton { text: invite_url.clone() }),
    }]] };
    let text = format!(
        "🔗 <b>{}</b> 的专属邀请链接\n\n<code>{}</code>\n\n📊 已成功邀请：<b>{}</b> 人\n🎁 每位好友通过此链接加入并完成验证，可获得 <b>+{}</b> 积分奖励。\n\n点击下方按钮即可复制链接。",
        escape_html(&group.title), escape_html(&invite_url), uses_count, group.settings.referral_reward_points
    );
    tg.send_message(sender.id, &text, Some("HTML"), Some(markup), None, None).await?;
    Ok(())
}

/// M6-02 & M6-06: Handle incoming `chat_join_request`
pub async fn handle_chat_join_request(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    req: &ChatJoinRequest,
) -> AppResult<()> {
    let Some(group) = state
        .storage
        .get_group_by_chat(&bot.id, req.chat.id)
        .await?
    else {
        return Ok(());
    };

    let mut inviter_hint = "自然搜索 / 公开链接".to_string();
    if let Some(il) = &req.invite_link {
        if let Some(rec) = state
            .storage
            .get_invite_link_by_url(&group.id, &il.invite_link)
            .await?
        {
            inviter_hint = format!("{} (<code>{}</code>)", escape_html(&rec.creator_name), rec.creator_tg_id);
            let _ = state.storage.increment_invite_link_uses(&rec.id).await;
            if rec.creator_tg_id != req.from.id {
                let _ = state
                    .storage
                    .upsert_referral(&ReferralLog {
                        id: Uuid::new_v4().to_string(),
                        group_id: group.id.clone(),
                        referrer_tg_id: rec.creator_tg_id,
                        invitee_tg_id: req.from.id,
                        reward_points: 0,
                        status: "pending".into(),
                        created_at: Utc::now().timestamp(),
                    })
                    .await;
            }
        }
    }

    let target_chat = group
        .settings
        .report
        .admin_log_chat_id
        .unwrap_or(group.tg_chat_id);

    let card = format!(
        "📩 <b>收到入群申请</b>\n\n群组：<b>{}</b>\n申请人：{} (<code>{}</code>)\n来源邀请：{}\n简介：{}",
        escape_html(&group.title),
        req.from.mention_html(),
        req.from.id,
        inviter_hint,
        escape_html(req.bio.as_deref().unwrap_or("无"))
    );

    let kb = InlineKeyboardMarkup {
        inline_keyboard: vec![vec![
            InlineKeyboardButton {
                text: "✅ 同意入群".into(),
                callback_data: Some(format!("joinreq:approve:{}:{}", req.chat.id, req.from.id)),
                url: None,
                copy_text: None,
            },
            InlineKeyboardButton {
                text: "❌ 拒绝入群".into(),
                callback_data: Some(format!("joinreq:decline:{}:{}", req.chat.id, req.from.id)),
                url: None,
                copy_text: None,
            },
        ]],
    };

    let _ = tg
        .send_message(target_chat, &card, Some("HTML"), Some(kb), None, None)
        .await;
    Ok(())
}

/// M6-06: Handle admin Approve / Decline callback for join request
pub async fn handle_join_request_callback(
    tg: &TelegramClient,
    callback_id: &str,
    from: &TgUser,
    msg: Option<&Message>,
    action: &str,
    target_chat_id: i64,
    applicant_id: i64,
) -> AppResult<()> {
    if !is_group_admin(tg, target_chat_id, from.id).await {
        let _ = tg
            .answer_callback_query(callback_id, Some("❌ 仅群管理员可审批入群申请"), true)
            .await;
        return Ok(());
    }

    let ok = if action == "approve" {
        tg.approve_chat_join_request(target_chat_id, applicant_id)
            .await
            .is_ok()
    } else {
        tg.decline_chat_join_request(target_chat_id, applicant_id)
            .await
            .is_ok()
    };

    let label = if action == "approve" {
        if ok { "✅ 已同意入群申请" } else { "⚠️ 审批失败（可能已处理）" }
    } else if ok {
        "❌ 已拒绝入群申请"
    } else {
        "⚠️ 操作失败（可能已处理）"
    };

    let _ = tg
        .answer_callback_query(callback_id, Some(label), false)
        .await;

    if let Some(m) = msg {
        let _ = tg
            .edit_message_text(
                m.chat.id,
                m.message_id,
                &format!(
                    "{label}\n申请人 ID：<code>{applicant_id}</code>\n审批管理员：{}",
                    from.mention_html()
                ),
                Some("HTML"),
                None,
            )
            .await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_tg_until_date() {
        let now = 1_700_000_000;
        assert_eq!(normalize_tg_until_date(now, Some(10)), None); // <30s -> permanent
        assert_eq!(normalize_tg_until_date(now, Some(600)), Some(now + 600));
        assert_eq!(normalize_tg_until_date(now, Some(400 * 86400)), None); // >366d -> permanent
        assert_eq!(normalize_tg_until_date(now, None), None);
    }
}
