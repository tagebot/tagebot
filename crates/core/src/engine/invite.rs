use crate::engine::moderation::is_group_admin;
use crate::error::AppResult;
use crate::models::{BotRecord, GroupRecord, InviteLinkRecord, ReferralLog};
use crate::state::AppState;
use crate::telegram::{
    escape_html, ChatJoinRequest, InlineKeyboardButton, InlineKeyboardMarkup, Message,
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

/// M6-01: Create or retrieve user's native Telegram tracked invite link.
pub async fn handle_native_invite_command(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
) -> AppResult<()> {
    if !group.settings.referral_enabled {
        let _ = tg
            .send_message(
                group.tg_chat_id,
                "ℹ️ 本群暂未开启邀请裂变奖励功能。",
                None,
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    if let Some(existing) = state
        .storage
        .get_user_invite_link(&group.id, sender.id)
        .await?
    {
        let _ = tg
            .send_message(
                group.tg_chat_id,
                &format!(
                    "🔗 {} 你的专属入群追踪链接：\n<code>{}</code>\n\n📊 已成功邀请：<b>{}</b> 人\n🎁 每成功邀请 1 位好友通过验证，奖励 <b>+{}</b> 积分！",
                    sender.mention_html(),
                    escape_html(&existing.invite_url),
                    existing.uses_count,
                    group.settings.referral_reward_points
                ),
                Some("HTML"),
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    let link_name = format!("TeleOps:{}", sender.id);
    match tg
        .create_chat_invite_link(
            group.tg_chat_id,
            Some(&link_name),
            group.settings.invite_require_approval,
        )
        .await
    {
        Ok(created) => {
            let rec = InviteLinkRecord {
                id: Uuid::new_v4().to_string(),
                group_id: group.id.clone(),
                creator_tg_id: sender.id,
                creator_name: sender.display_name(),
                invite_url: created.invite_link.clone(),
                name: link_name,
                creates_join_request: created.creates_join_request,
                uses_count: 0,
                is_revoked: false,
                created_at: Utc::now().timestamp(),
            };
            state.storage.create_invite_link(&rec).await?;
            let _ = tg
                .send_message(
                    group.tg_chat_id,
                    &format!(
                        "🔗 {} 已为你生成专属群组追踪邀请链接：\n<code>{}</code>\n\n🎁 好友通过此链接入群并完成验证后，你将自动获得 <b>+{}</b> 积分！",
                        sender.mention_html(),
                        escape_html(&rec.invite_url),
                        group.settings.referral_reward_points
                    ),
                    Some("HTML"),
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
        }
        Err(_) => {
            // Fallback to Deep Link if bot lacks can_invite_users permission
            let fallback = if !bot.username.is_empty() {
                format!(
                    "https://t.me/{}?start=ref_{}_{}",
                    bot.username, group.id, sender.id
                )
            } else {
                "请先授予机器人「通过链接邀请用户」权限".to_string()
            };
            let _ = tg
                .send_message(
                    group.tg_chat_id,
                    &format!(
                        "🔗 {} 你的专属邀请链接：\n<code>{}</code>\n\n🎁 好友入群通过验证后奖励 <b>+{}</b> 积分！",
                        sender.mention_html(),
                        fallback,
                        group.settings.referral_reward_points
                    ),
                    Some("HTML"),
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
        }
    }
    Ok(())
}

/// M6-04: `/invitetop` invite leaderboard
pub async fn handle_invite_top(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
) -> AppResult<()> {
    let links = state.storage.list_invite_links(&group.id, 10).await?;
    if links.is_empty() {
        let _ = tg
            .send_message(
                group.tg_chat_id,
                "📊 暂无邀请记录，发送 /invite 生成你的专属邀请链接吧！",
                None,
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    let mut lines = vec![format!(
        "🏆 <b>{} 邀请排行榜 Top 10</b>\n",
        escape_html(&group.title)
    )];
    for (idx, l) in links.iter().enumerate() {
        let medal = match idx {
            0 => "🥇",
            1 => "🥈",
            2 => "🥉",
            _ => "•",
        };
        lines.push(format!(
            "{medal} <b>{}</b> — 成功邀请 <b>{}</b> 人",
            escape_html(&l.creator_name),
            l.uses_count
        ));
    }
    let _ = tg
        .send_message(
            group.tg_chat_id,
            &lines.join("\n"),
            Some("HTML"),
            None,
            Some(msg.message_id),
            msg.message_thread_id,
        )
        .await;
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
            },
            InlineKeyboardButton {
                text: "❌ 拒绝入群".into(),
                callback_data: Some(format!("joinreq:decline:{}:{}", req.chat.id, req.from.id)),
                url: None,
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
