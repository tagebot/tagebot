//! Reusable private service feedback workflow. Lottery redemptions create the
//! first case type; other service flows can create cases through the same API.
use crate::error::AppResult;
use crate::models::{BotRecord, PointsLedger, ServiceFeedbackReport, ServiceFeedbackSession};
use crate::state::AppState;
use crate::telegram::{
    escape_html, CallbackQuery, InlineKeyboardButton, InlineKeyboardMarkup, Message, TelegramClient,
    User,
};
use chrono::Utc;
use uuid::Uuid;

fn rating_keyboard(case_id: &str, dimension: &str) -> InlineKeyboardMarkup {
    InlineKeyboardMarkup {
        inline_keyboard: vec![(1..=5)
            .map(|score| InlineKeyboardButton {
                text: format!("{score} ⭐"),
                callback_data: Some(format!("feedback:rating:{case_id}:{dimension}:{score}")),
                url: None,
                copy_text: None,
            })
            .collect()],
    }
}

async fn send_case_list(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    user: &User,
) -> AppResult<()> {
    let groups = state.storage.list_groups(Some(&bot.id), None).await?;
    let mut cases = Vec::new();
    for group in groups {
        cases.extend(
            state
                .storage
                .list_service_feedback_cases(&bot.id, &group.id, Some(user.id), 100)
                .await?,
        );
    }
    cases.sort_by_key(|case| case.due_at);
    cases.retain(|case| matches!(case.status.as_str(), "pending" | "overdue"));
    if cases.is_empty() {
        let _ = tg
            .send_message(
                user.id,
                "📭 暂无待提交的服务体验报告。",
                None,
                None,
                None,
                None,
            )
            .await;
        return Ok(());
    }
    let mut rows=Vec::new();
    for case in cases.iter().take(20) {
        let group_label=state.storage.get_group(&case.group_id).await?
            .filter(|group|group.bot_id==bot.id&&group.tg_chat_id==case.tg_chat_id)
            .map(|group|group.title)
            .unwrap_or_else(||"群组信息不可用".into());
        let label=format!("{} · {} · {}",group_label,case.service_name,if case.status=="overdue"{"已逾期"}else{"待提交"});
        let label=if label.chars().count()>64 {format!("{}…",label.chars().take(63).collect::<String>())} else {label};
        rows.push(vec![InlineKeyboardButton {
            text: label,
            callback_data: Some(format!("feedback:start:{}", case.id)),
            url: None,
            copy_text: None,
        }]);
    }
    let _ = tg
        .send_message(
            user.id,
            "📝 请选择要填写的体验报告：",
            None,
            Some(InlineKeyboardMarkup {
                inline_keyboard: rows,
            }),
            None,
            None,
        )
        .await;
    Ok(())
}

/// Returns true when the DM was consumed by the experience-report workflow.
pub async fn handle_private_message(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    msg: &Message,
    user: &User,
) -> AppResult<bool> {
    let text = msg.text.as_deref().unwrap_or("").trim();
    let parsed = super::admin_group::parse_group_command(text, &bot.username);
    let report_command = text == "体验报告"
        || text == "服务反馈"
        || text == "report experience"
        || matches!(&parsed,super::admin_group::ParsedGroupCommand::Command{command,..} if command=="/experience"||command=="/feedback");
    if report_command {
        send_case_list(state, bot, tg, user).await?;
        return Ok(true);
    }
    let Some(session) = state
        .storage
        .get_service_feedback_session(&bot.id, user.id)
        .await?
    else {
        return Ok(false);
    };
    if text.is_empty() || text.starts_with('/') {
        return Ok(false);
    }
    let Some(case) = state
        .storage
        .get_service_feedback_case(&session.case_id)
        .await?
    else {
        return Ok(false);
    };
    let group = state.storage.get_group(&case.group_id).await?;
    if case.bot_id != bot.id
        || case.group_id != session.group_id
        || case.tg_user_id != user.id
        || !group.as_ref().is_some_and(|g| g.bot_id == bot.id && g.tg_chat_id == case.tg_chat_id)
    {
        let _ = tg
            .send_message(
                user.id,
                "该报告任务与当前机器人不匹配，请重新发送“体验报告”。",
                None,
                None,
                None,
                None,
            )
            .await;
        return Ok(true);
    }
    if session.satisfaction_rating.is_none()
        || session.service_quality_rating.is_none()
        || session.staff_quality_rating.is_none()
    {
        let _ = tg
            .send_message(
                user.id,
                "请先使用上方按钮完成 1–5 分评价，再发送文字报告。",
                None,
                None,
                None,
                None,
            )
            .await;
        return Ok(true);
    }
    if text.chars().count() > 2000 {
        let _ = tg
            .send_message(
                user.id,
                "报告最多 2000 字，请精简后重新发送。",
                None,
                None,
                None,
                None,
            )
            .await;
        return Ok(true);
    }
    let report = ServiceFeedbackReport {
        id: Uuid::new_v4().to_string(),
        case_id: case.id.clone(),
        group_id: case.group_id.clone(),
        bot_id: bot.id.clone(),
        tg_user_id: user.id,
        satisfaction_rating: session.satisfaction_rating.unwrap_or(0),
        service_quality_rating: session.service_quality_rating.unwrap_or(0),
        staff_quality_rating: session.staff_quality_rating.unwrap_or(0),
        report_text: text.to_string(),
        created_at: Utc::now().timestamp(),
    };
    if state
        .storage
        .submit_service_feedback_report(&report)
        .await?
    {
        let _ = tg
            .send_message(
                user.id,
                "✅ 感谢提交体验报告，记录已保存。",
                None,
                None,
                None,
                None,
            )
            .await;
    } else {
        let _ = tg
            .send_message(
                user.id,
                "该报告已提交或任务已失效。发送“体验报告”可查看其他待办。",
                None,
                None,
                None,
                None,
            )
            .await;
    }
    Ok(true)
}

/// Handles only callbacks belonging to this subsystem.
pub async fn handle_callback(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    cb: &CallbackQuery,
    data: &str,
) -> AppResult<bool> {
    if !data.starts_with("feedback:") {
        return Ok(false);
    }
    let Some(msg) = cb
        .message
        .as_ref()
        .filter(|m| m.chat.chat_type == "private" && m.chat.id == cb.from.id)
    else {
        tg.answer_callback_query(&cb.id, Some("请在私聊机器人中填写体验报告。"), true)
            .await?;
        return Ok(true);
    };
    let _ = msg;
    if cb.from.is_bot {
        tg.answer_callback_query(&cb.id, Some("机器人账号不能提交报告。"), true)
            .await?;
        return Ok(true);
    }
    let parts: Vec<&str> = data.split(':').collect();
    if parts.len() == 3 && parts[1] == "start" {
        let Some(case) = state.storage.get_service_feedback_case(parts[2]).await? else {
            tg.answer_callback_query(&cb.id, Some("报告任务不存在。"), true)
                .await?;
            return Ok(true);
        };
        if case.bot_id != bot.id
            || case.tg_user_id != cb.from.id
            || !matches!(case.status.as_str(), "pending" | "overdue")
        {
            tg.answer_callback_query(&cb.id, Some("这条报告不属于当前用户或已处理。"), true)
                .await?;
            return Ok(true);
        }
        let Some(group)=state.storage.get_group(&case.group_id).await? else {
            tg.answer_callback_query(&cb.id,Some("报告所属群组已不可用。"),true).await?;
            return Ok(true);
        };
        if group.bot_id!=bot.id||group.tg_chat_id!=case.tg_chat_id {
            tg.answer_callback_query(&cb.id,Some("报告所属群组与当前机器人不匹配。"),true).await?;
            return Ok(true);
        }
        let now = Utc::now().timestamp();
        let session = ServiceFeedbackSession {
            bot_id: bot.id.clone(),
            group_id: case.group_id.clone(),
            tg_user_id: cb.from.id,
            case_id: case.id.clone(),
            satisfaction_rating: None,
            service_quality_rating: None,
            staff_quality_rating: None,
            updated_at: now,
        };
        state
            .storage
            .save_service_feedback_session(&session)
            .await?;
        let cfg = group.settings.service_feedback;
        let intro = cfg
            .private_prompt
            .replace("{service}", &escape_html(&case.service_name));
        let _ = tg.answer_callback_query(&cb.id, None, false).await;
        let text = format!("{}\n\n{}", intro, cfg.satisfaction_prompt);
        let _ = tg
            .send_message(
                cb.from.id,
                &text,
                Some("HTML"),
                Some(rating_keyboard(&case.id, "s")),
                None,
                None,
            )
            .await;
        return Ok(true);
    }
    if parts.len() == 5 && parts[1] == "rating" {
        let case_id = parts[2];
        let dimension = parts[3];
        let Ok(score) = parts[4].parse::<i64>() else {
            tg.answer_callback_query(&cb.id, Some("评分无效。"), true)
                .await?;
            return Ok(true);
        };
        if !(1..=5).contains(&score) {
            tg.answer_callback_query(&cb.id, Some("评分请选择 1 到 5。"), true)
                .await?;
            return Ok(true);
        }
        let Some(mut session) = state
            .storage
            .get_service_feedback_session(&bot.id, cb.from.id)
            .await?
        else {
            tg.answer_callback_query(&cb.id, Some("报告流程已过期，请重新发送“体验报告”。"), true)
                .await?;
            return Ok(true);
        };
        if session.case_id != case_id {
            tg.answer_callback_query(&cb.id, Some("该按钮属于另一条报告，请使用最新消息。"), true)
                .await?;
            return Ok(true);
        }
        let Some(case) = state.storage.get_service_feedback_case(case_id).await? else {
            tg.answer_callback_query(&cb.id, Some("报告任务不存在。"), true)
                .await?;
            return Ok(true);
        };
        if case.bot_id != bot.id || case.group_id != session.group_id || case.tg_user_id != cb.from.id {
            tg.answer_callback_query(&cb.id, Some("报告任务不属于当前用户。"), true)
                .await?;
            return Ok(true);
        }
        let Some(group)=state.storage.get_group(&case.group_id).await? else {
            tg.answer_callback_query(&cb.id,Some("报告所属群组已不可用。"),true).await?;
            return Ok(true);
        };
        if group.bot_id!=bot.id||group.tg_chat_id!=case.tg_chat_id {
            tg.answer_callback_query(&cb.id,Some("报告所属群组与当前机器人不匹配。"),true).await?;
            return Ok(true);
        }
        let cfg = group.settings.service_feedback;
        let (next_dim, next_prompt) = match dimension {
            "s" if session.satisfaction_rating.is_none() => {
                session.satisfaction_rating = Some(score);
                ("q", cfg.service_quality_prompt.as_str())
            }
            "q" if session.satisfaction_rating.is_some()
                && session.service_quality_rating.is_none() =>
            {
                session.service_quality_rating = Some(score);
                ("t", cfg.staff_quality_prompt.as_str())
            }
            "t" if session.satisfaction_rating.is_some()
                && session.service_quality_rating.is_some()
                && session.staff_quality_rating.is_none() =>
            {
                session.staff_quality_rating = Some(score);
                ("done", cfg.report_prompt.as_str())
            }
            _ => {
                tg.answer_callback_query(&cb.id, Some("评分步骤已完成或顺序不正确。"), true)
                    .await?;
                return Ok(true);
            }
        };
        session.updated_at = Utc::now().timestamp();
        state
            .storage
            .save_service_feedback_session(&session)
            .await?;
        let _ = tg
            .answer_callback_query(&cb.id, Some("已记录"), false)
            .await;
        if next_dim == "done" {
            let _ = tg
                .send_message(cb.from.id, next_prompt, None, None, None, None)
                .await;
        } else {
            let _ = tg
                .send_message(
                    cb.from.id,
                    next_prompt,
                    None,
                    Some(rating_keyboard(case_id, next_dim)),
                    None,
                    None,
                )
                .await;
        }
        return Ok(true);
    }
    tg.answer_callback_query(&cb.id, Some("报告按钮无效，请重新发送“体验报告”。"), true)
        .await?;
    Ok(true)
}

pub async fn process_due_cases(state: &AppState) -> AppResult<usize> {
    let now = Utc::now().timestamp();
    let due = state
        .storage
        .list_due_service_feedback_cases(now, 50)
        .await?;
    let mut processed = 0;
    for case in due {
        if !state
            .storage
            .claim_service_feedback_case(&case.id, &case.bot_id, &case.group_id, now)
            .await?
        {
            continue;
        }
        let Some(group) = state.storage.get_group(&case.group_id).await? else {
            state
                .storage
                .release_service_feedback_case(&case.id, &case.bot_id, &case.group_id)
                .await?;
            continue;
        };
        if group.id != case.group_id || group.bot_id != case.bot_id || group.tg_chat_id != case.tg_chat_id {
            state
                .storage
                .release_service_feedback_case(&case.id, &case.bot_id, &case.group_id)
                .await?;
            continue;
        }
        let Some(bot) = state.storage.get_bot(&case.bot_id).await? else {
            state
                .storage
                .release_service_feedback_case(&case.id, &case.bot_id, &case.group_id)
                .await?;
            continue;
        };
        let tg = match state.tg_client(&bot) {
            Ok(tg) => tg,
            Err(e) => {
                state
                    .storage
                    .release_service_feedback_case(&case.id, &case.bot_id, &case.group_id)
                    .await?;
                return Err(e);
            }
        };
        let cfg = &group.settings.service_feedback;
        let mut penalty_applied = case.penalty_applied_at;
        let penalty_result: AppResult<bool> = if penalty_applied.is_some() { Ok(true) } else { match cfg.penalty_action.as_str() {
            "deduct_points" => {
                let amount = cfg.penalty_points.clamp(1, 1_000_000);
                state
                    .storage
                    .atomic_adjust_points(&PointsLedger {
                        id: format!("service-feedback-penalty:{}", case.id),
                        group_id: case.group_id.clone(),
                        tg_user_id: case.tg_user_id,
                        delta: -amount,
                        balance_after: 0,
                        source: "service_feedback_penalty".into(),
                        remark: format!("逾期未提交{}体验报告", case.service_name),
                        created_at: case.due_at,
                    })
                    .await
                    .map(|_| true)
            }
            "mute" => {
                tg.restrict_chat_member(
                    case.tg_chat_id,
                    case.tg_user_id,
                    false,
                    Some(now + cfg.mute_seconds.clamp(60, 30 * 24 * 3600)),
                )
                .await
            }
            "ban" => {
                tg.ban_chat_member(case.tg_chat_id, case.tg_user_id, None)
                    .await
            }
            _ => Ok(false),
        }};
        let penalty_message = match penalty_result {
            Ok(true) => {
                if penalty_applied.is_none() {
                    if let Err(error)=state.storage.mark_service_feedback_penalty_applied(&case.id,&case.bot_id,&case.group_id,now).await {
                        let _=state.storage.release_service_feedback_case(&case.id,&case.bot_id,&case.group_id).await;
                        return Err(error);
                    }
                    penalty_applied=Some(now);
                }
                "已按群组设置执行处罚。"
            }
            Ok(false) => "未配置处罚动作。",
            Err(error) => {
                tracing::warn!(case_id=%case.id,error=%error,"Feedback penalty failed");
                "处罚执行失败，请群管理员检查机器人权限。"
            }
        };
        let name = format!(
            "<a href=\"tg://user?id={}\">{}</a>",
            case.tg_user_id,
            escape_html(&case.display_name)
        );
        let notice = cfg
            .overdue_notice_template
            .replace("{user}", &name)
            .replace("{service}", &escape_html(&case.service_name))
            .replace("{penalty}", penalty_message);
        match tg
            .send_message(case.tg_chat_id, &notice, Some("HTML"), None, None, None)
            .await
        {
            Ok(_) => {
                state
                    .storage
                    .finish_service_feedback_overdue(&case.id, &case.bot_id, &case.group_id, now, penalty_applied)
                    .await?
            }
            Err(error) => {
                state
                    .storage
                    .release_service_feedback_case(&case.id, &case.bot_id, &case.group_id)
                    .await?;
                tracing::warn!(case_id=%case.id,error=%error,"Feedback overdue notice failed; case will retry");
            }
        }
        processed += 1;
    }
    Ok(processed)
}
