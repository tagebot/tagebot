use crate::error::{AppError, AppResult};
use crate::models::{
    BotRecord, GroupLotteryConfig, GroupRecord, Lottery, LotteryEntry, ScheduledJob,
};
use crate::state::AppState;
use crate::telegram::{
    escape_html, InlineKeyboardButton, InlineKeyboardMarkup, Message, TelegramClient,
    User as TgUser,
};
use chrono::{DateTime, FixedOffset, Utc};
use rand::{seq::SliceRandom, Rng};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

static DRAW_LOCKS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static COMMAND_CONFIG_LOCKS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

pub struct CommandConfigGuard(String);
impl Drop for CommandConfigGuard {
    fn drop(&mut self) {
        if let Some(locks) = COMMAND_CONFIG_LOCKS.get() {
            locks.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
        }
    }
}

/// Serialize command edits for this group within the running application.
pub fn acquire_command_config_lock(group_id: &str) -> AppResult<CommandConfigGuard> {
    let mut locks = COMMAND_CONFIG_LOCKS.get_or_init(|| Mutex::new(HashSet::new()))
        .lock().unwrap_or_else(|e| e.into_inner());
    if !locks.insert(group_id.to_string()) {
        return Err(AppError::Conflict("该群指令配置正在修改，请稍后重试".into()));
    }
    Ok(CommandConfigGuard(group_id.to_string()))
}

struct DrawLockGuard(String);
impl Drop for DrawLockGuard {
    fn drop(&mut self) {
        if let Some(m) = DRAW_LOCKS.get() {
            m.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
        }
    }
}

fn acquire_draw_lock(lottery_id: &str) -> AppResult<DrawLockGuard> {
    let set = DRAW_LOCKS.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
    if !guard.insert(lottery_id.to_string()) {
        return Err(AppError::Conflict("该抽奖正在处理报名、开奖或取消，请稍后重试；本次未扣积分".into()));
    }
    Ok(DrawLockGuard(lottery_id.to_string()))
}

fn parse_blacklist(raw: &str) -> HashSet<i64> {
    raw.split(|c| c == ',' || c == '，' || c == '\n' || c == ' ')
        .filter_map(|s| s.trim().parse::<i64>().ok())
        .collect()
}

fn effective_sponsor(lottery: &Lottery, cfg: &GroupLotteryConfig) -> String {
    if !lottery.conditions.sponsor.trim().is_empty() {
        lottery.conditions.sponsor.trim().to_string()
    } else {
        cfg.default_sponsor.trim().to_string()
    }
}

fn format_sponsor_line(sponsor: &str) -> String {
    if sponsor.is_empty() {
        String::new()
    } else {
        format!("🤝 <b>本场开奖赞助商</b>：{}", escape_html(sponsor))
    }
}

fn render_draw_announcement(
    lottery: &Lottery,
    cfg: &GroupLotteryConfig,
    total: usize,
    winner_lines: &str,
    winner_count: usize,
) -> String {
    let sponsor = effective_sponsor(lottery, cfg);
    let sponsor_line = format_sponsor_line(&sponsor);
    let custom = lottery.conditions.draw_announcement_template.trim();
    if !custom.is_empty() {
        let winners_list = if winner_lines.is_empty() {
            if total == 0 { "本场暂无参与者" } else { "本场暂无中奖者" }
        } else {
            winner_lines
        };
        return custom
            .replace("{title}", &escape_html(&lottery.title))
            .replace("{total}", &total.to_string())
            .replace("{winnerCount}", &winner_count.to_string())
            .replace("{winnersList}", winners_list)
            .replace("{sponsorLine}", &sponsor_line)
            .replace("{sponsor}", &escape_html(&sponsor));
    }

    if total == 0 {
        cfg.draw_no_participants_template.replace("{title}", &escape_html(&lottery.title))
    } else if winner_count == 0 {
        cfg.no_winner_template.replace("{title}", &escape_html(&lottery.title))
    } else {
        cfg.draw_result_template
            .replace("{title}", &escape_html(&lottery.title))
            .replace("{total}", &total.to_string())
            .replace("{winnersList}", winner_lines)
            .replace("{sponsorLine}", &sponsor_line)
            .replace("{sponsor}", &escape_html(&sponsor))
    }
}

/// Build the actual post-draw announcement, honoring an optional per-lottery
/// template and falling back to group-level templates when it is empty.
pub fn format_lottery_draw_announcement(
    lottery: &Lottery,
    cfg: &GroupLotteryConfig,
    total: usize,
    winners: &[LotteryEntry],
) -> String {
    let winner_lines = winners.iter().map(|winner| {
        let link = format!(
            "<a href=\"tg://user?id={}\">{}</a>",
            winner.tg_user_id,
            escape_html(&winner.display_name)
        );
        cfg.draw_prize_template
            .replace("{nickNameLink}", &link)
            .replace("{prizeName}", &escape_html(&winner.prize_name))
    }).collect::<Vec<_>>();
    let render = |visible_count: usize| {
        let mut visible = winner_lines.iter().take(visible_count).cloned().collect::<Vec<_>>().join("\n");
        let omitted = winner_lines.len().saturating_sub(visible_count);
        if omitted > 0 {
            if !visible.is_empty() { visible.push('\n'); }
            visible.push_str(&format!("<i>另有 {omitted} 位中奖者，完整名单请查看参与名单。</i>"));
        }
        render_draw_announcement(lottery, cfg, total, &visible, winners.len())
    };

    let full = render(winner_lines.len());
    if full.chars().count() <= 4096 { return full; }

    // Keep the result message within Telegram's limit while retaining the
    // winner total and pointing members to the complete list in the dashboard.
    let mut low = 0usize;
    let mut high = winner_lines.len();
    while low < high {
        let mid = low + (high - low + 1) / 2;
        if render(mid).chars().count() <= 4096 { low = mid; }
        else { high = mid - 1; }
    }
    render(low)
}

/// Render a representative result announcement for the private preview flow.
pub fn format_lottery_draw_preview(lottery: &Lottery, cfg: &GroupLotteryConfig) -> String {
    let sample_winners = if lottery.prizes.is_empty() {
        vec![("示例群友", lottery.prize.as_str())]
    } else {
        lottery.prizes.iter().take(3).map(|prize| ("示例群友", prize.name.as_str())).collect()
    };
    let winner_lines = sample_winners.iter().map(|(name, prize)| {
        let link = format!("<b>{}</b>", escape_html(name));
        cfg.draw_prize_template
            .replace("{nickNameLink}", &link)
            .replace("{prizeName}", &escape_html(prize))
    }).collect::<Vec<_>>().join("\n");
    let mut preview_lottery = lottery.clone();
    preview_lottery.conditions.draw_announcement_template = if lottery.conditions.draw_announcement_template.trim().is_empty() {
        // A preview should display the configured result format even when the
        // activity intentionally inherits the group-level template.
        cfg.draw_result_template.clone()
    } else {
        lottery.conditions.draw_announcement_template.clone()
    };
    let text = render_draw_announcement(&preview_lottery, cfg, 12, &winner_lines, sample_winners.len());
    format!("<b>🎉 开奖公告预览（示例内容，不会开奖）</b>\n\n{text}")
}

pub fn format_lottery_card(
    lottery: &Lottery,
    cfg: &GroupLotteryConfig,
    participants: i64,
) -> (String, InlineKeyboardMarkup) {
    // Prize list formatted via prize_list_template
    let prize_list = if !lottery.prizes.is_empty() {
        lottery
            .prizes
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let row = cfg
                    .prize_list_template
                    .replace("{prizeName}", &escape_html(&p.name))
                    .replace("{prizeCount}", &p.quantity.to_string());
                format!("{}. {row}", i + 1)
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        cfg.prize_list_template
            .replace("{prizeName}", &escape_html(&lottery.prize))
            .replace("{prizeCount}", &lottery.winner_count.to_string())
    };

    // Conditions
    let mut cond_lines: Vec<String> = Vec::new();
    if lottery.cost_points > 0 {
        cond_lines.push(format!("• 消耗积分：<b>{}</b> 分", lottery.cost_points));
    } else {
        cond_lines.push("• 参与费用：<b>免费</b>".to_string());
    }
    let min_points = lottery.min_points.max(cfg.default_min_points);
    if min_points > 0 {
        cond_lines.push(format!("• 最低持有积分：<b>{}</b> 分", min_points));
    }
    if lottery.conditions.min_join_days > 0 {
        cond_lines.push(format!("• 入群时长：满 <b>{}</b> 天", lottery.conditions.min_join_days));
    }
    if lottery.conditions.min_messages > 0 {
        cond_lines.push(format!("• 群内发言：满 <b>{}</b> 条", lottery.conditions.min_messages));
    }
    let min_speech_days = lottery.conditions.min_continuous_speech.max(cfg.default_continuous_speech);
    if min_speech_days > 0 {
        cond_lines.push(format!(
            "• 连续群内发言：满 <b>{}</b> 天",
            min_speech_days
        ));
    }
    if lottery.conditions.min_checkins > 0 {
        cond_lines.push(format!("• 累计签到：满 <b>{}</b> 次", lottery.conditions.min_checkins));
    }
    if lottery.conditions.min_invites > 0 {
        cond_lines.push(format!("• 有效邀请：满 <b>{}</b> 人", lottery.conditions.min_invites));
    }
    if lottery.conditions.require_username {
        cond_lines.push("• 账号要求：<b>必须设置 Telegram 用户名</b>".to_string());
    }
    if lottery.conditions.forbid_admins {
        cond_lines.push("• 公平规则：<b>群管理员不可参与</b>".to_string());
    }
    if !lottery.conditions.required_chats.is_empty() {
        let chat_names: Vec<String> = lottery
            .conditions
            .required_chats
            .iter()
            .map(|c| {
                let label = if c.title.is_empty() {
                    c.chat_id.to_string()
                } else {
                    escape_html(&c.title)
                };
                if !c.invite_link.is_empty() {
                    format!("<a href=\"{}\">{}</a>", escape_html(&c.invite_link), label)
                } else {
                    format!("<b>{label}</b>")
                }
            })
            .collect();
        cond_lines.push(format!("• 必须关注/加入：{}", chat_names.join("、")));
    }
    let sponsor = effective_sponsor(lottery, cfg);
    if !sponsor.is_empty() {
        cond_lines.push(format!("• 开奖赞助商：<b>{}</b>", escape_html(&sponsor)));
    }

    let draw_rule = match lottery.draw_type.as_str() {
        "count" => format!(
            "🎯 开奖条件：满 <b>{}</b> 人自动开奖",
            lottery.max_participants.unwrap_or(10)
        ),
        "time" => {
            if let Some(ts) = lottery.draw_at {
                let offset = FixedOffset::east_opt(8 * 3600).unwrap();
                let dt = DateTime::from_timestamp(ts, 0)
                    .map(|d| d.with_timezone(&offset).format("%Y-%m-%d %H:%M UTC+8").to_string())
                    .unwrap_or_else(|| ts.to_string());
                format!("⏰ 开奖时间：<b>{dt}</b>")
            } else {
                "⏰ 开奖方式：定时开奖".to_string()
            }
        }
        _ => "🎲 开奖方式：管理员手动开奖".to_string(),
    };

    let desc_block = if lottery.description.trim().is_empty() {
        String::new()
    } else {
        format!("\n📝 {}\n", escape_html(&lottery.description))
    };

    let tpl = if !lottery.conditions.announcement_template.trim().is_empty() {
        &lottery.conditions.announcement_template
    } else {
        match lottery.conditions.lottery_mode.as_str() {
            "task" => &cfg.task_lottery_template,
            "lotto" => &cfg.lotto_lottery_template,
            "points" => &cfg.points_lottery_template,
            "speech" => &cfg.speech_lottery_template,
            _ => &cfg.basic_lottery_template,
        }
    };

    let mut text = tpl
        .replace("{title}", &escape_html(&lottery.title))
        .replace("{desc}", &desc_block)
        .replace("{prizeList}", &prize_list)
        .replace("{conditions}", &cond_lines.join("\n"))
        .replace("{drawRule}", &draw_rule)
        .replace("{participants}", &participants.to_string())
        .replace("{sponsor}", &escape_html(&sponsor));
    if !lottery.conditions.join_command.is_empty() {
        text.push_str(&format!("\n\n🗣 发送 <code>{}</code> 会报名；每人首次报名消耗 {} 积分，重复发送不重复扣分。",
            escape_html(&lottery.conditions.join_command),lottery.cost_points.max(0)));
    }

    let kb = InlineKeyboardMarkup {
        inline_keyboard: vec![vec![InlineKeyboardButton {
            text: format!("🎟️ 立即参与抽奖 ({participants})"),
            callback_data: Some(format!("lottery:join:{}", lottery.id)),
            url: None,
            copy_text: None,
        }]],
    };

    (text, kb)
}

pub async fn publish_lottery_to_group(
    state: &AppState,
    bot: &BotRecord,
    lottery: &mut Lottery,
) -> AppResult<Option<String>> {
    let group = state.storage.get_group(&lottery.group_id).await?
        .ok_or_else(|| AppError::NotFound("抽奖目标群组不存在".into()))?;
    if group.bot_id != bot.id || lottery.bot_id != bot.id || group.tg_chat_id != lottery.tg_chat_id {
        return Err(AppError::Conflict("抽奖的机器人或群号与当前群组记录不一致，请核对群组后重新创建活动".into()));
    }
    if !group.is_active || !bot.is_active || !matches!(group.chat_type.as_str(), "group" | "supergroup") {
        return Err(AppError::BadRequest("目标群组或机器人不可用，无法发布抽奖".into()));
    }
    let cfg = group.settings.lottery;

    let tg = state.tg_client(bot)?;
    let (text, kb) = format_lottery_card(lottery, &cfg, 0);
    let sent = tg
        .send_message(
            lottery.tg_chat_id,
            &text,
            Some("HTML"),
            Some(kb),
            None,
            None,
        )
        .await?;
    lottery.tg_message_id = sent.message_id;
    state.storage.update_lottery(lottery).await?;

    // New lottery cards are retained in chat and always pinned. Old stored
    // group settings may still contain pin_lottery_message=false, so do not
    // let that legacy switch silently disable the new behavior.
    let pin_warning = match tg.pin_chat_message(lottery.tg_chat_id, sent.message_id, false).await {
        Ok(true) => None,
        Ok(false) => Some("活动卡片已发送并保留在群内，但 Telegram 未确认置顶；请确认机器人是群管理员且拥有置顶消息权限（can_pin_messages）。".to_string()),
        Err(error) => {
            tracing::warn!(%error, group_id=%group.id, lottery_id=%lottery.id, "Lottery card was published but could not be pinned");
            Some("活动卡片已发送并保留在群内，但自动置顶失败；请确认机器人是群管理员且拥有置顶消息权限（can_pin_messages）。".to_string())
        }
    };

    if lottery.draw_type == "time" {
        if let Some(draw_at) = lottery.draw_at {
            let job = ScheduledJob {
                id: Uuid::new_v4().to_string(),
                job_type: "lottery_draw".to_string(),
                payload_json: json!({ "lottery_id": lottery.id }).to_string(),
                run_at: draw_at,
                status: "pending".to_string(),
                last_error: None,
                created_at: Utc::now().timestamp(),
            };
            state.storage.enqueue_job(&job).await?;
        }
    }
    Ok(pin_warning)
}

pub async fn refresh_lottery_card(state: &AppState, lottery_id: &str) -> AppResult<()> {
    let Some(lottery) = state.storage.get_lottery(lottery_id).await? else {
        return Ok(());
    };
    if lottery.status != "active" || lottery.tg_message_id <= 0 {
        return Ok(());
    }
    let cfg = state
        .storage
        .get_group(&lottery.group_id)
        .await?
        .map(|g| g.settings.lottery)
        .unwrap_or_default();
    if let Some(bot) = state.storage.get_bot(&lottery.bot_id).await? {
        let tg = state.tg_client(&bot)?;
            let (text, kb) = format_lottery_card(&lottery, &cfg, lottery.participant_count);
            tg
                .edit_message_text(
                    lottery.tg_chat_id,
                    lottery.tg_message_id,
                    &text,
                    Some("HTML"),
                    Some(kb),
                )
                .await?;
    }
    Ok(())
}

/// Handle group lottery query command (default: `抽奖`) with auto-delete
pub async fn handle_group_lottery_query(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
) -> AppResult<()> {
    let cfg = &group.settings.lottery;
    let del_secs = cfg.query_delete_secs;
    if del_secs > 0 {
        schedule_delete(state, &bot.id, group.tg_chat_id, msg.message_id, del_secs).await;
    }

    let active: Vec<Lottery> = state
        .storage
        .list_lotteries(Some(&group.id), None)
        .await?
        .into_iter()
        .filter(|l| l.status == "active")
        .collect();

    if active.is_empty() {
        if let Ok(sent) = tg
            .send_message(
                group.tg_chat_id,
                &cfg.no_lottery_template,
                Some("HTML"),
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await
        {
            schedule_delete(state, &bot.id, group.tg_chat_id, sent.message_id, del_secs).await;
        }
        return Ok(());
    }

    let mut list_lines = Vec::new();
    let mut rows = Vec::new();
    for (idx, l) in active.iter().enumerate() {
        list_lines.push(format!(
            "{}. <b>{}</b> — 已参与 {} 人（名额 {} 人）",
            idx + 1,
            escape_html(&l.title),
            l.participant_count,
            l.winner_count
        ));
        rows.push(vec![InlineKeyboardButton {
            text: format!("🎟️ 参与：{} ({}人)", l.title, l.participant_count),
            callback_data: Some(format!("lottery:join:{}", l.id)),
            url: None,
            copy_text: None,
        }]);
    }

    let text = cfg
        .query_summary_template
        .replace("{count}", &active.len().to_string())
        .replace("{list}", &list_lines.join("\n"));

    if let Ok(sent) = tg
        .send_message(
            group.tg_chat_id,
            &text,
            Some("HTML"),
            Some(InlineKeyboardMarkup {
                inline_keyboard: rows,
            }),
            Some(msg.message_id),
            msg.message_thread_id,
        )
        .await
    {
        schedule_delete(state, &bot.id, group.tg_chat_id, sent.message_id, del_secs).await;
    }
    Ok(())
}

async fn schedule_delete(state: &AppState, bot_id: &str, chat_id: i64, msg_id: i64, secs: i64) {
    if secs <= 0 || msg_id <= 0 {
        return;
    }
    let now = Utc::now().timestamp();
    let _ = state
        .storage
        .enqueue_job(&ScheduledJob {
            id: Uuid::new_v4().to_string(),
            job_type: "delete_message".to_string(),
            payload_json: json!({ "bot_id": bot_id, "chat_id": chat_id, "message_id": msg_id })
                .to_string(),
            run_at: now + secs,
            status: "pending".to_string(),
            last_error: None,
            created_at: now,
        })
        .await;
}

struct JoinResponse<'a> { tg: &'a TelegramClient, message: Option<&'a Message> }
impl JoinResponse<'_> {
    async fn answer_callback_query(&self, id: &str, text: Option<&str>, alert: bool) -> AppResult<bool> {
        if let Some(msg)=self.message {
            self.tg.send_message(msg.chat.id,text.unwrap_or("报名请求已处理"),None,None,Some(msg.message_id),msg.message_thread_id).await?;
            Ok(true)
        } else { self.tg.answer_callback_query(id,text,alert).await }
    }
}

pub fn normalize_join_command(command: &str) -> AppResult<String> {
    let command=command.trim();
    if command.is_empty() { return Ok(String::new()); }
    if command.chars().count()>32 { return Err(AppError::BadRequest("报名口令不能超过 32 个字符".into())); }
    let valid=if let Some(slash)=command.strip_prefix('/') {
        !slash.is_empty() && slash.bytes().all(|c|c.is_ascii_alphanumeric() || c==b'_')
    } else { command.chars().all(|c|c.is_alphanumeric() || c=='_') };
    if !valid { return Err(AppError::BadRequest("报名口令仅支持文字数字下划线，或 /英文命令，不支持空格和 @".into())); }
    Ok(if command.starts_with('/') {command.to_ascii_lowercase()} else {command.into()})
}

/// Recognize sponsor redemption actions only in a group served by this bot.
/// `/hx <code>` can be sent directly; the Chinese form must reply to this
/// bot's own message so ordinary discussion cannot accidentally redeem a prize.
pub fn parse_group_redeem_request(msg: &Message, bot: &BotRecord) -> Option<String> {
    if !matches!(msg.chat.chat_type.as_str(), "group" | "supergroup") {
        return None;
    }
    let text = msg.text.as_deref()?.trim();
    if let crate::engine::admin_group::ParsedGroupCommand::Command { command, args } =
        crate::engine::admin_group::parse_group_command(text, &bot.username)
    {
        if command == "/hx" {
            return Some(args);
        }
    }

    let mut parts = text.splitn(2, char::is_whitespace);
    if parts.next()? != "核销" {
        return None;
    }
    let reply = msg.reply_to_message.as_deref()?;
    if reply.chat.id != msg.chat.id || reply.sender_chat.is_some() {
        return None;
    }
    let replied_bot = reply.from.as_ref().filter(|user| user.is_bot)?;
    let is_this_bot = if bot.tg_bot_id > 0 {
        replied_bot.id == bot.tg_bot_id
    } else {
        replied_bot.username.as_deref().is_some_and(|username| {
            !bot.username.is_empty()
                && username.trim_start_matches('@').eq_ignore_ascii_case(bot.username.trim_start_matches('@'))
        })
    };
    is_this_bot.then(|| parts.next().unwrap_or("").trim().to_string())
}

pub async fn validate_join_command(state: &AppState, group: &GroupRecord, command: &str, except_id: Option<&str>) -> AppResult<String> {
    let normalized=normalize_join_command(command)?;
    if normalized.is_empty() { return Ok(normalized); }
    let reserved=["/start","/checkin","/sign","/my","/me","/level","/top","/rank","/help","/shop","/mall","/use","/invite","/invitelink","/invitetop","/settings","/panel","/hb","/redpacket","/report","/admin","/manage","/addpoints","/removepoints","/ban","/dban","/unban","/kick","/mute","/unmute","/warn","/unwarn","/resetwarn","/wl","/unwl","/info","/myredemptions","/mywins","/prize","/verifywin","/hx"];
    let lower=normalized.to_ascii_lowercase();
    let built_in=reserved.iter().any(|name|*name==lower || name.trim_start_matches('/')==lower)
        || ["加分","加积分","增加积分","减分","扣分","扣积分","减少积分","查积分","封禁","解封","禁言","解除禁言","踢出","警告","查询信息","管理","核销"].contains(&normalized.as_str());
    if built_in || (group.settings.curfew.commands_enabled && [&group.settings.curfew.start_command,&group.settings.curfew.end_command].iter().any(|s|normalize_join_command(s).ok().as_deref()==Some(normalized.as_str()))) || (group.settings.level_content_permissions.enabled && [&group.settings.level_content_permissions.whitelist_add_command, &group.settings.level_content_permissions.whitelist_remove_command].iter().any(|s|normalize_join_command(s).ok().as_deref()==Some(normalized.as_str()))) || [&group.settings.checkin_keyword,&group.settings.checkin_rank_command,
        &group.settings.checkin_calendar_command,&group.settings.lottery.query_command,&group.settings.report.command].iter().any(|s|normalize_join_command(s).ok().as_deref()==Some(normalized.as_str())) {
        return Err(AppError::BadRequest("报名口令不能与签到或机器人已有指令重复".into()));
    }
    if state.storage.list_lotteries(Some(&group.id),None).await?.iter().any(|l|l.status=="active"
        && Some(l.id.as_str())!=except_id && normalize_join_command(&l.conditions.join_command).ok().as_deref()==Some(normalized.as_str())) {
        return Err(AppError::Conflict("本群已有进行中的抽奖使用该口令".into()));
    }
    Ok(normalized)
}

pub async fn handle_join_command(state: &AppState, bot: &BotRecord, group: &GroupRecord, tg: &TelegramClient, msg: &Message, from: &TgUser) -> AppResult<bool> {
    let text=msg.text.as_deref().unwrap_or("").trim();
    if text.is_empty() { return Ok(false); }
    let username=bot.username.trim().trim_start_matches('@');
    let text=if let Some(addressed)=text.strip_prefix('@') {
        let mut words=addressed.splitn(2,char::is_whitespace);
        let mention=words.next().unwrap_or("");
        if username.is_empty() || !mention.eq_ignore_ascii_case(username) {return Ok(false);}
        words.next().unwrap_or("").trim()
    } else {text};
    let candidate=if text.starts_with('/') {
        let (name,mention)=text.split_once('@').map_or((text,None),|(name,mention)|(name,Some(mention)));
        if mention.is_some_and(|name|username.is_empty() || !name.eq_ignore_ascii_case(username)) { return Ok(false); }
        name.to_ascii_lowercase()
    } else { text.into() };
    // Most discussion messages cannot be enrollment commands; avoid scanning
    // activity history for sentences, mentions, emoji or argument-bearing text.
    if candidate.is_empty() || normalize_join_command(&candidate).is_err() {return Ok(false);}
    let lotteries=state.storage.list_lotteries(Some(&group.id),None).await?;
    let matches:Vec<_>=lotteries.into_iter().filter(|l|l.bot_id==bot.id && l.tg_chat_id==msg.chat.id && l.status=="active"
        && !l.conditions.join_command.is_empty() && l.conditions.join_command==candidate).collect();
    if matches.is_empty() { return Ok(false); }
    if matches.len()>1 {
        tg.send_message(msg.chat.id,"有多个活动使用相同报名口令，请联系管理员修改；本次没有报名或扣分。",None,None,Some(msg.message_id),msg.message_thread_id).await?;
        return Ok(true);
    }
    if from.is_bot || msg.sender_chat.is_some() { return Ok(true); }
    handle_lottery_join_inner(state,tg,"",from,&matches[0].id,Some(msg)).await?;
    Ok(true)
}

pub async fn handle_lottery_join(state: &AppState, tg: &TelegramClient, callback_id: &str, from: &TgUser, lottery_id: &str) -> AppResult<()> {
    handle_lottery_join_inner(state,tg,callback_id,from,lottery_id,None).await
}

async fn handle_lottery_join_inner(
    state: &AppState,
    tg: &TelegramClient,
    callback_id: &str,
    from: &TgUser,
    lottery_id: &str,
    message: Option<&Message>,
) -> AppResult<()> {
    let response = JoinResponse {tg,message};
    let Some(lottery) = state.storage.get_lottery(lottery_id).await? else {
        let _ = response
            .answer_callback_query(callback_id, Some("抽奖不存在"), true)
            .await;
        return Ok(());
    };
    let group = state.storage.get_group(&lottery.group_id).await?;
    let cfg = group.as_ref().map(|g| g.settings.lottery.clone()).unwrap_or_default();

    if lottery.status != "active" || lottery.draw_at.is_some_and(|at| at<=Utc::now().timestamp()) {
        let msg = cfg
            .join_failed_template
            .replace("{reason}", "该抽奖已结束");
        let _ = response.answer_callback_query(callback_id, Some(&msg), true).await;
        return Ok(());
    }

    let now = Utc::now().timestamp();
    let member = Some(super::ensure_member(state,&lottery.group_id,from).await?);
    let current_points = member.as_ref().map(|m| m.points).unwrap_or(0);
    let msg_count = member.as_ref().map(|m| m.message_count).unwrap_or(0);
    let checkin_count = member.as_ref().map(|m| m.total_checkins).unwrap_or(0);
    let join_days = member
        .as_ref()
        .map(|m| (now - m.joined_at).max(0) / 86400)
        .unwrap_or(0);

    let fail = |reason: String| cfg.join_failed_template.replace("{reason}", &reason);
    // Repeat requests report the existing entry before re-checking a balance
    // that may already have been reduced by the first enrollment.
    if state.storage.list_lottery_entries(&lottery.id).await?.iter().any(|e|e.tg_user_id==from.id) {
        let _=response.answer_callback_query(callback_id,Some(&cfg.already_joined_template),false).await;
        return Ok(());
    }

    // M7-03: require_username
    if lottery.conditions.require_username
        && from.username.as_deref().unwrap_or("").trim().is_empty()
    {
        let _ = response
            .answer_callback_query(
                callback_id,
                Some(&fail("参与本场抽奖必须先设置 Telegram 用户名 (@username)".into())),
                true,
            )
            .await;
        return Ok(());
    }

    // M7-04: forbid_admins
    if lottery.conditions.forbid_admins {
        let role=match tg.get_chat_member(lottery.tg_chat_id,from.id).await {
            Ok(member)=>member,
            Err(error)=> {
                let _=response.answer_callback_query(callback_id,Some(&fail("暂时无法确认群身份，请稍后重试".into())),true).await;
                return Err(error);
            }
        };
        if matches!(role.status.as_str(),"creator"|"administrator") {
        let _ = response
            .answer_callback_query(
                callback_id,
                Some(&fail("本场抽奖已开启「禁止群管理员参与」".into())),
                true,
            )
            .await;
        return Ok(());
        }
    }

    // M7-03: min_invites
    if lottery.conditions.min_invites > 0 {
        let invited = state
            .storage
            .get_user_invite_link(&lottery.group_id, from.id)
            .await?
            .map(|l| l.uses_count)
            .unwrap_or(0);
        if invited < lottery.conditions.min_invites {
            let _ = response
                .answer_callback_query(
                    callback_id,
                    Some(&fail(format!(
                        "邀请人数不足！需至少邀请 {} 人（当前 {} 人）",
                        lottery.conditions.min_invites, invited
                    ))),
                    true,
                )
                .await;
            return Ok(());
        }
    }

    if lottery.conditions.min_join_days > 0 && join_days < lottery.conditions.min_join_days {
        let _ = response
            .answer_callback_query(
                callback_id,
                Some(&fail(format!(
                    "入群需满 {} 天（当前 {} 天）",
                    lottery.conditions.min_join_days, join_days
                ))),
                true,
            )
            .await;
        return Ok(());
    }
    let req_msgs = lottery.conditions.min_messages;
    if req_msgs > 0 && msg_count < req_msgs {
        let _ = response
            .answer_callback_query(
                callback_id,
                Some(&fail(format!("群内发言需满 {req_msgs} 条（当前 {msg_count} 条）"))),
                true,
            )
            .await;
        return Ok(());
    }
    let required_days = lottery.conditions.min_continuous_speech.max(cfg.default_continuous_speech);
    if required_days > 0 {
        let offset = group.as_ref().map(|g| g.settings.timezone_offset_hours).unwrap_or(8);
        let (today, yesterday) = super::points::group_today_date(offset);
        let days = state.storage.get_user_streak(&lottery.group_id, from.id).await?
            .filter(|s| s.last_active_date == today || s.last_active_date == yesterday)
            .map_or(0, |s| s.current_streak);
        if days < required_days {
            let _ = response.answer_callback_query(callback_id,
                Some(&fail(format!("连续发言需满 {required_days} 天（当前 {days} 天）"))), true).await;
            return Ok(());
        }
    }
    if lottery.conditions.min_checkins > 0 && checkin_count < lottery.conditions.min_checkins {
        let _ = response
            .answer_callback_query(
                callback_id,
                Some(&fail(format!(
                    "累计签到需满 {} 次（当前 {} 次）",
                    lottery.conditions.min_checkins, checkin_count
                ))),
                true,
            )
            .await;
        return Ok(());
    }
    let min_pts = lottery.min_points.max(cfg.default_min_points);
    if min_pts > 0 && current_points < min_pts {
        let _ = response
            .answer_callback_query(
                callback_id,
                Some(&fail(format!(
                    "最低持有积分需达 {min_pts} 分（当前 {current_points} 分）"
                ))),
                true,
            )
            .await;
        return Ok(());
    }
    if lottery.cost_points > 0 && current_points < lottery.cost_points {
        let _ = response
            .answer_callback_query(
                callback_id,
                Some(&fail(format!(
                    "参与需消耗 {} 积分（当前 {} 分）",
                    lottery.cost_points, current_points
                ))),
                true,
            )
            .await;
        return Ok(());
    }

    let bot_id = if lottery.conditions.required_chats.is_empty() { 0 } else {
        state.storage.get_bot(&lottery.bot_id).await?.map_or(0, |b| b.tg_bot_id)
    };
    for req_chat in &lottery.conditions.required_chats {
        let joined = super::pipeline::check_required_membership(tg, req_chat.chat_id, from.id, bot_id).await;
        if joined.is_none() {
            let _ = response.answer_callback_query(callback_id,
                Some(&fail("暂时无法核验关注状态，请联系管理员检查机器人权限及目标 ID".into())), true).await;
            return Ok(());
        }
        if joined == Some(false) {
            let title = if req_chat.title.is_empty() {
                req_chat.chat_id.to_string()
            } else {
                req_chat.title.clone()
            };
            let _ = response
                .answer_callback_query(
                    callback_id,
                    Some(&fail(format!("请先关注/加入「{title}」"))),
                    true,
                )
                .await;
            return Ok(());
        }
    }

    let entry = LotteryEntry {
        id: Uuid::new_v4().to_string(),
        lottery_id: lottery.id.clone(),
        tg_user_id: from.id,
        username: from.username.clone().unwrap_or_default(),
        display_name: from.display_name(),
        is_winner: false,
        prize_name: String::new(),
        redeem_code: String::new(),
        redeem_status: String::new(),
        redeemed_by: String::new(),
        redeemed_at: None,
        redeem_code_expires_at: None,
        created_at: now,
    };
    // Coordinate enrollment with the existing draw/cancel snapshot in this
    // process. Database transactions additionally serialize balance/entry writes.
    let enrollment_guard=match acquire_draw_lock(&lottery.id) {
        Ok(guard)=>guard,
        Err(error)=> {
            let _=response.answer_callback_query(callback_id,Some(&fail(error.to_string())),true).await;
            return Ok(());
        }
    };
    let enrollment=state.storage.atomic_join_lottery(&entry,min_pts).await;
    drop(enrollment_guard); // count-based drawing takes the same lock below.
    let inserted = match enrollment {
        Ok(inserted) => inserted,
        Err(error) => {
            let _ = response.answer_callback_query(callback_id, Some(&fail(error.to_string())), true).await;
            return Err(error);
        }
    };
    if !inserted {
        let _ = response
            .answer_callback_query(callback_id, Some(&cfg.already_joined_template), false)
            .await;
        return Ok(());
    }


    let entries = state.storage.list_lottery_entries(&lottery.id).await?;
    let count = entries.len() as i64;

    let ok_popup = if lottery.conditions.lottery_mode == "lotto" {
        cfg.lotto_join_template
            .replace("{participants}", &count.to_string())
    } else {
        cfg.join_success_template
            .replace("{participants}", &count.to_string())
    };
    let _ = response
        .answer_callback_query(callback_id, Some(&ok_popup), false)
        .await;

    let (card_text, kb) = format_lottery_card(&lottery, &cfg, count);
    if lottery.tg_message_id > 0 {
        let _ = tg
            .edit_message_text(
                lottery.tg_chat_id,
                lottery.tg_message_id,
                &card_text,
                Some("HTML"),
                Some(kb),
            )
            .await;
    }

    if lottery.draw_type == "count" {
        if let Some(max_p) = lottery.max_participants {
            if count >= max_p {
                let _ = draw_lottery(state, &lottery.id).await;
            }
        }
    }

    Ok(())
}

pub async fn draw_lottery(state: &AppState, lottery_id: &str) -> AppResult<Vec<LotteryEntry>> {
    let _lock = acquire_draw_lock(lottery_id)?;

    let mut lottery = state
        .storage
        .get_lottery(lottery_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Lottery not found".into()))?;

    if lottery.status != "active" {
        return Err(AppError::BadRequest("Lottery is not active".into()));
    }

    let cfg = state
        .storage
        .get_group(&lottery.group_id)
        .await?
        .map(|g| g.settings.lottery)
        .unwrap_or_default();

    let all_entries = state.storage.list_lottery_entries(&lottery.id).await?;
    let total = all_entries.len();

    let mut blacklist = HashSet::new();
    if lottery.conditions.use_group_silent_blacklist && cfg.silent_blacklist_enabled {
        blacklist.extend(parse_blacklist(&cfg.silent_blacklist_user_ids));
    }
    blacklist.extend(parse_blacklist(&lottery.conditions.silent_blacklist_user_ids));

    let mut eligible: Vec<LotteryEntry> = all_entries
        .into_iter()
        .filter(|e| !blacklist.contains(&e.tg_user_id))
        .collect();

    // M7-02: Strategy selection across 7 lottery modes (rank-based vs cryptographic random)
    match lottery.conditions.lottery_mode.as_str() {
        "speech_rank" => {
            let mut scores: HashMap<i64, i64> = HashMap::new();
            for e in &eligible {
                let cnt = state
                    .storage
                    .get_member(&lottery.group_id, e.tg_user_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|m| m.message_count)
                    .unwrap_or(0);
                scores.insert(e.tg_user_id, cnt);
            }
            sort_entries_by_score(&mut eligible, &scores);
        }
        "invite_rank" => {
            let mut scores: HashMap<i64, i64> = HashMap::new();
            for e in &eligible {
                let cnt = state
                    .storage
                    .get_user_invite_link(&lottery.group_id, e.tg_user_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|l| l.uses_count)
                    .unwrap_or(0);
                scores.insert(e.tg_user_id, cnt);
            }
            sort_entries_by_score(&mut eligible, &scores);
        }
        _ => {
            let mut rng = rand::thread_rng();
            eligible.shuffle(&mut rng);
        }
    }

    let mut prize_slots: Vec<String> = Vec::new();
    if !lottery.prizes.is_empty() {
        for p in &lottery.prizes {
            for _ in 0..p.quantity.max(1) {
                prize_slots.push(p.name.clone());
            }
        }
    } else {
        for _ in 0..lottery.winner_count.max(1) {
            prize_slots.push(lottery.prize.clone());
        }
    }

    // M7-04: Optional recheck_on_draw (verify candidate is still in group/required chats; auto-substitute if not)
    let bot_opt = state.storage.get_bot(&lottery.bot_id).await?;
    let tg_opt = bot_opt.as_ref().and_then(|b| state.tg_client(b).ok());

    let mut winners: Vec<LotteryEntry> = Vec::new();
    let mut winner_triples: Vec<(i64, String)> = Vec::new();
    let mut slot_idx = 0usize;

    for entry in eligible {
        if slot_idx >= prize_slots.len() {
            break;
        }
        if lottery.conditions.recheck_on_draw {
            let tg = tg_opt.as_ref().ok_or_else(|| AppError::Telegram("无法核验开奖资格，请检查机器人配置".into()))?;
            let bot_id = bot_opt.as_ref().map_or(0, |b| b.tg_bot_id);
            let in_group = super::pipeline::check_required_membership(tg, lottery.tg_chat_id, entry.tg_user_id, bot_id).await
                .ok_or_else(|| AppError::Telegram("无法核验开奖群成员身份，请检查机器人权限或稍后重试".into()))?;
            if !in_group { continue; }
            let mut all_subs_ok = true;
            for rc in &lottery.conditions.required_chats {
                let joined = super::pipeline::check_required_membership(tg, rc.chat_id, entry.tg_user_id, bot_id).await
                    .ok_or_else(|| AppError::Telegram("无法核验开奖所需关注状态，请检查目标 ID 及机器人管理员权限".into()))?;
                if !joined { all_subs_ok = false; break; }
            }
            if !all_subs_ok { continue; }
        }
        let prize_name = prize_slots[slot_idx].clone();
        slot_idx += 1;
        let mut w = entry;
        w.is_winner = true;
        w.prize_name = prize_name.clone();
        w.redeem_code.clear();
        w.redeem_status = "pending".to_string();
        winner_triples.push((w.tg_user_id, prize_name));
        winners.push(w);
    }

    if !winner_triples.is_empty() {
        state
            .storage
            .mark_lottery_winners(&lottery.id, &winner_triples)
            .await?;
    }

    lottery.status = "drawn".to_string();
    lottery.drawn_at = Some(Utc::now().timestamp());
    state.storage.update_lottery(&lottery).await?;

    if let Some(bot) = state.storage.get_bot(&lottery.bot_id).await? {
        if let Ok(tg) = state.tg_client(&bot) {
            let announce = format_lottery_draw_announcement(&lottery, &cfg, total, &winners);

            if let Ok(sent_res) = tg
                .send_message(lottery.tg_chat_id, &announce, Some("HTML"), None, None, None)
                .await
            {
                if cfg.pin_result_message {
                    let _ = tg
                        .pin_chat_message(lottery.tg_chat_id, sent_res.message_id, false)
                        .await;
                }
            }

            // Issue a short-lived code only when a winner requests one in DM.
            for w in &winners {
                let dm = cfg
                    .congrats_dm_template
                    .replace("{title}", &escape_html(&lottery.title))
                    .replace("{prizeName}", &escape_html(&w.prize_name))
                    .replace("{redeemCode}", "请私聊机器人发送「中奖码」获取 15 分钟有效码")
                    .replace("{sponsorLine}", &format_sponsor_line(&effective_sponsor(&lottery, &cfg)))
                    .replace("{sponsor}", &escape_html(&effective_sponsor(&lottery, &cfg)));
                let _ = tg
                    .send_message(w.tg_user_id, &dm, Some("HTML"), None, None, None)
                    .await;
            }

            if lottery.tg_message_id > 0 {
                let closed_text = format!(
                    "🏁 <b>[已开奖] {}</b>\n👥 参与人数：{} 人\n🏆 中奖人数：{} 人",
                    escape_html(&lottery.title),
                    total,
                    winners.len()
                );
                let _ = tg
                    .edit_message_text(
                        lottery.tg_chat_id,
                        lottery.tg_message_id,
                        &closed_text,
                        Some("HTML"),
                        None,
                    )
                    .await;
            }
        }
    }

    Ok(winners)
}

pub async fn cancel_lottery(state: &AppState, lottery_id: &str) -> AppResult<()> {
    let _lock=acquire_draw_lock(lottery_id)?;
    let mut lottery = state
        .storage
        .get_lottery(lottery_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Lottery not found".into()))?;
    if lottery.status != "active" {
        return Err(AppError::BadRequest("Lottery is not active".into()));
    }

    let cfg = state
        .storage
        .get_group(&lottery.group_id)
        .await?
        .map(|g| g.settings.lottery)
        .unwrap_or_default();

    if lottery.cost_points > 0 {
        let entries = state.storage.list_lottery_entries(&lottery.id).await?;
        for e in entries {
            state.storage.atomic_adjust_points(&crate::models::PointsLedger {
                id:format!("lottery-refund:{}:{}",lottery.id,e.tg_user_id),group_id:lottery.group_id.clone(),
                tg_user_id:e.tg_user_id,delta:lottery.cost_points,balance_after:0,source:"lottery_refund".into(),
                remark:format!("抽奖取消退还积分：{}",lottery.title),created_at:Utc::now().timestamp()
            }).await?;
        }
    }

    lottery.status = "cancelled".to_string();
    state.storage.update_lottery(&lottery).await?;

    // Send group cancellation notice
    if let Some(bot) = state.storage.get_bot(&lottery.bot_id).await? {
        if let Ok(tg) = state.tg_client(&bot) {
            let refund_note = if lottery.cost_points > 0 {
                cfg.cancel_refund_text.clone()
            } else {
                String::new()
            };
            let notice = cfg
                .cancel_group_notice_template
                .replace("{title}", &escape_html(&lottery.title))
                .replace("{refundNote}", &escape_html(&refund_note));
            let _ = tg
                .send_message(lottery.tg_chat_id, &notice, Some("HTML"), None, None, None)
                .await;
        }
    }
    Ok(())
}

/// Winner private DM: `/mywins` or `中奖码` to view their lottery redeem codes
pub async fn handle_my_wins_dm(
    state: &AppState,
    bot_id: &str,
    tg: &TelegramClient,
    sender: &TgUser,
) -> AppResult<()> {
    let wins = state.storage.list_user_winning_entries(bot_id, sender.id, 20).await?;
    if wins.is_empty() {
        let _ = tg
            .send_message(
                sender.id,
                "📭 你暂时还没有中奖记录，快去群里参与抽奖吧！",
                None,
                None,
                None,
                None,
            )
            .await;
        return Ok(());
    }

    let now=Utc::now().timestamp();
    let mut lines = vec!["🏆 <b>我的中奖记录</b>\n".to_string()];
    for (idx, w) in wins.iter().enumerate() {
        let lottery = state.storage.get_lottery(&w.lottery_id).await?;
        let Some(lottery) = lottery.filter(|l| l.bot_id == bot_id) else {
            lines.push(format!("{}. <b>{}</b> — ⚠️ 活动信息暂不可用",idx+1,escape_html(&w.prize_name)));
            continue;
        };
        let group = state.storage.get_group(&lottery.group_id).await?;
        if !group.as_ref().is_some_and(|g|g.bot_id==bot_id&&g.id==lottery.group_id&&g.tg_chat_id==lottery.tg_chat_id) {
            tracing::error!(lottery_id=%lottery.id,group_id=%lottery.group_id,"Lottery group ownership mismatch; refusing to issue a redeem code");
            lines.push(format!("{}. <b>{}</b> — ⚠️ 群组信息不匹配，暂不能生成核销码",idx+1,escape_html(&w.prize_name)));
            continue;
        }
        let group_label = group.as_ref().filter(|g| g.bot_id == bot_id && g.id == lottery.group_id)
            .map(|g| format!("{} (<code>{}</code>)",escape_html(&g.title),lottery.tg_chat_id))
            .unwrap_or_else(||format!("群 <code>{}</code>",lottery.tg_chat_id));
        let status = if w.redeem_status == "used" {
            format!("✅ 已兑奖{}",w.redeemed_at.map(|ts|format!("（{}）",chrono::DateTime::<Utc>::from_timestamp(ts,0).map(|d|d.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default())).unwrap_or_default())
        } else {
            let code_info=if let Some(active)=state.storage.get_current_lottery_redeem_code(bot_id,&lottery.group_id,&w.id,now).await? {Some(active)} else {
                let mut issued=None;
                for _ in 0..100 {
                    let code=format!("{:04}",rand::thread_rng().gen_range(0..10_000));let expires=now+15*60;
                    if state.storage.issue_lottery_redeem_code(bot_id,&lottery.group_id,&w.id,&code,now,expires).await? {issued=Some((code,expires));break;}
                    if let Some(active)=state.storage.get_current_lottery_redeem_code(bot_id,&lottery.group_id,&w.id,now).await? {issued=Some(active);break;}
                }
                issued
            };
            let Some((code,expires))=code_info else {lines.push(format!("{}. <b>{}</b> — ⚠️ 暂时无法生成核销码，请稍后重试",idx+1,escape_html(&w.prize_name)));continue;};
            format!("⏳ 待核销：<code>{}</code>（有效至 {} UTC）",code,chrono::DateTime::<Utc>::from_timestamp(expires,0).map(|d|d.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default())
        };
        let cfg=group.as_ref().filter(|g|g.bot_id==bot_id).map(|g|g.settings.lottery.clone()).unwrap_or_default();
        let sponsor=effective_sponsor(&lottery,&cfg);let s=sponsor.trim();
        let sponsor_hint = if !s.is_empty() {format!(" | 赞助商：{}",escape_html(s))} else {String::new()};
        lines.push(format!(
            "{}. <b>{}</b> — {}\n   群组：{}{}",
            idx + 1,
            escape_html(&w.prize_name),
            status,
            group_label,
            sponsor_hint
        ));
    }
    lines.push("\n💡 核销方式：赞助商或群管理员在活动所属群回复机器人任意消息发送「核销 1234」，或在该群使用 <code>/hx 1234</code>。核销码 15 分钟有效，过期后重新发送「中奖码」即可换新码。".to_string());

    let _ = tg
        .send_message(sender.id, &lines.join("\n"), Some("HTML"), None, None, None)
        .await;
    Ok(())
}

/// Sponsor or administrator verifies a prize strictly within the selected group.
pub async fn handle_sponsor_verify_win_dm(
    state: &AppState,
    bot_id: &str,
    tg: &TelegramClient,
    sender: &TgUser,
    args_raw: &str,
) -> AppResult<bool> {
    let args: Vec<_> = args_raw.split_whitespace().collect();
    if args.len() != 2 {
        let _ = tg.send_message(sender.id,"核销已简化：请在活动所属群回复机器人任意消息发送「核销 1234」，或直接使用 <code>/hx 1234</code>。",Some("HTML"),None,None,None).await;
        return Ok(true);
    }
    let Ok(tg_chat_id)=args[0].parse::<i64>() else {
        let _ = tg.send_message(sender.id,"群ID格式不正确，请从中奖记录中复制群ID。",None,None,None,None).await;
        return Ok(true);
    };
    let Some(group)=state.storage.get_group_by_chat(bot_id,tg_chat_id).await? else {
        let _ = tg.send_message(sender.id,"该群未由当前机器人管理，无法核销。",None,None,None,None).await;
        return Ok(true);
    };
    verify_win_in_group(
        state, bot_id, tg, Some(sender), false, &group, args[1],
        VerifyWinResponse { chat_id: sender.id, reply_to_message_id: None, message_thread_id: None },
    ).await
}

/// Sponsor/admin redemption from the lottery's own group. An anonymous admin
/// is allowed only when Telegram identifies the sender as this exact group.
pub async fn handle_sponsor_verify_win_group(
    state: &AppState,
    bot_id: &str,
    tg: &TelegramClient,
    group: &crate::models::GroupRecord,
    msg: &Message,
    sender: Option<&TgUser>,
    code_raw: &str,
) -> AppResult<bool> {
    let response = VerifyWinResponse {
        chat_id: msg.chat.id,
        reply_to_message_id: (msg.message_id > 0).then_some(msg.message_id),
        message_thread_id: msg.message_thread_id,
    };
    let anonymous_admin = crate::engine::admin_group::is_anonymous_group_admin_message(msg)
        && msg.chat.id == group.tg_chat_id;
    let sender = if anonymous_admin {
        None
    } else {
        sender.filter(|user| !user.is_bot && user.id > 0 && msg.sender_chat.is_none())
    };
    if group.bot_id != bot_id || group.tg_chat_id != msg.chat.id || !group.is_active
        || (!anonymous_admin && sender.is_none())
    {
        send_verify_win_response(tg, response, "❌ 只能在本机器人管理的开奖群内操作。", None).await;
        return Ok(true);
    }
    verify_win_in_group(state, bot_id, tg, sender, anonymous_admin, group, code_raw, response).await
}

#[derive(Clone, Copy)]
struct VerifyWinResponse {
    chat_id: i64,
    reply_to_message_id: Option<i64>,
    message_thread_id: Option<i64>,
}

async fn send_verify_win_response(
    tg: &TelegramClient,
    response: VerifyWinResponse,
    text: &str,
    parse_mode: Option<&str>,
) {
    let _ = tg.send_message(
        response.chat_id, text, parse_mode, None,
        response.reply_to_message_id, response.message_thread_id,
    ).await;
}

async fn verify_win_in_group(
    state: &AppState,
    bot_id: &str,
    tg: &TelegramClient,
    sender: Option<&TgUser>,
    anonymous_admin: bool,
    group: &crate::models::GroupRecord,
    code_raw: &str,
    response: VerifyWinResponse,
) -> AppResult<bool> {
    let code=code_raw.trim();
    if code.len()!=4||!code.bytes().all(|byte|byte.is_ascii_digit()){
        send_verify_win_response(tg,response,"用法：在开奖群回复机器人消息发送「核销 1234」，或发送 <code>/hx 1234</code>。",Some("HTML")).await;
        return Ok(true);
    }
    let Some(entry)=state.storage.get_lottery_entry_by_redeem_code(bot_id,&group.id,code).await? else{
        send_verify_win_response(tg,response,"❌ 核销失败：核销码无效，或您无权核销本群奖品。",None).await;
        return Ok(true);
    };
    let Some(lottery)=state.storage.get_lottery(&entry.lottery_id).await? else{return Ok(true)};
    if lottery.bot_id!=bot_id||lottery.group_id!=group.id||lottery.tg_chat_id!=group.tg_chat_id{
        tracing::error!(lottery_id=%lottery.id,group_id=%group.id,bot_id=%bot_id,"Lottery redemption record does not belong to the selected group or bot");
        send_verify_win_response(tg,response,"❌ 核销失败：该中奖记录不属于本群。",None).await;
        return Ok(true);
    }
    let cfg=group.settings.lottery.clone();
    let sponsor=effective_sponsor(&lottery,&cfg);

    // Authorize sponsor (match numeric ID or @username) OR admin of this exact group.
    let mut authorized=false;
    if !sponsor.is_empty(){
        let clean_sponsor=sponsor.trim_start_matches('@').to_lowercase();
        if let Some(sender)=sender {
            if clean_sponsor==sender.id.to_string(){authorized=true;}else if let Some(uname)=&sender.username{if uname.to_lowercase()==clean_sponsor{authorized=true;}}
        }
    }
    if !authorized && anonymous_admin { authorized=true; }
    if !authorized {
        if let Some(sender)=sender {
            if let Ok(cm)=tg.get_chat_member(lottery.tg_chat_id,sender.id).await {
                if cm.user.id==sender.id && (cm.status=="creator"||cm.status=="administrator") {authorized=true;}
            }
        }
    }
    if !authorized{
        send_verify_win_response(tg,response,"❌ 核销失败：核销码无效，或您无权核销本群奖品。",None).await;
        return Ok(true);
    }
    if entry.redeem_status=="used"{
        ensure_redemption_feedback_case(state,tg,&lottery,&entry,&sponsor,entry.redeemed_at.unwrap_or_else(||Utc::now().timestamp())).await?;
        send_verify_win_response(tg,response,&format!("⚠️ 兑换码 <code>{}</code> 已在本群核销（核销人：{}）。",escape_html(code),escape_html(&entry.redeemed_by)),Some("HTML")).await;
        return Ok(true);
    }
    if entry.redeem_code_expires_at.map_or(true,|expires|expires<=Utc::now().timestamp()){
        send_verify_win_response(tg,response,"⌛ 该核销码已过期，请中奖用户私聊机器人发送「中奖码」重新获取。",None).await;
        return Ok(true);
    }
    let now=Utc::now().timestamp();
    let operator=if anonymous_admin { "Telegram 匿名管理员".to_string() } else {
        sender.map(|sender|sender.username.as_ref().map(|u|format!("@{u}")).unwrap_or_else(||sender.display_name()))
            .unwrap_or_else(||"未知管理员".into())
    };
    let redeemed=state.storage.mark_lottery_entry_redeemed(bot_id,&group.id,&entry.id,code,&operator,now).await?;
    if !redeemed{
        send_verify_win_response(tg,response,"⚠️ 该核销码已被使用、已失效或不属于当前群组，请核对后再试。",None).await;
        return Ok(true);
    }
    ensure_redemption_feedback_case(state,tg,&lottery,&entry,&sponsor,now).await?;
    send_verify_win_response(tg,response,&format!("✅ <b>赞助商奖品核销成功！</b>\n\n🎉 活动：<b>{}</b>\n🎁 奖品：<b>{}</b>\n🔑 兑换码：<code>{}</code>\n👤 中奖人：{} (<code>{}</code>)\n🤝 核销人：{}\n🏘 群组：{}",escape_html(&lottery.title),escape_html(&entry.prize_name),escape_html(code),escape_html(&entry.display_name),entry.tg_user_id,escape_html(&operator),escape_html(&group.title)),Some("HTML")).await;
    Ok(true)
}

async fn ensure_redemption_feedback_case(state:&AppState,tg:&TelegramClient,lottery:&Lottery,entry:&LotteryEntry,sponsor:&str,redeemed_at:i64)->AppResult<()> {
    let Some(group)=state.storage.get_group(&lottery.group_id).await? else{return Ok(())};
    if group.bot_id!=lottery.bot_id||group.tg_chat_id!=lottery.tg_chat_id||!lottery.conditions.require_service_feedback||!group.settings.service_feedback.enabled{return Ok(())}
    let cfg=&group.settings.service_feedback;let due_days=cfg.due_days.clamp(1,365);
    let service_name=format!("{} · {}",cfg.service_label.trim(),entry.prize_name);
    let case_id=format!("lottery-redemption:{}",entry.id);
    if let Some(existing)=state.storage.get_service_feedback_case(&case_id).await? {
        if existing.bot_id==lottery.bot_id&&existing.group_id==lottery.group_id&&existing.tg_user_id==entry.tg_user_id{return Ok(())}
        tracing::error!(case_id=%case_id,expected_group=%lottery.group_id,actual_group=%existing.group_id,"Feedback case ownership mismatch; refusing to send or mutate cross-group case");
        return Ok(());
    }
    state.storage.create_service_feedback_case(&crate::models::ServiceFeedbackCase{
        id:case_id,group_id:lottery.group_id.clone(),bot_id:lottery.bot_id.clone(),
        tg_chat_id:lottery.tg_chat_id,tg_user_id:entry.tg_user_id,display_name:entry.display_name.clone(),
        source_type:"lottery_redemption".into(),source_id:entry.id.clone(),service_name:service_name.clone(),service_provider:sponsor.to_string(),
        due_at:redeemed_at+due_days*86_400,status:"pending".into(),notice_sent_at:None,penalty_applied_at:None,created_at:redeemed_at,
    }).await?;
    let prompt=cfg.private_prompt.replace("{service}",&escape_html(&service_name));
    let _=tg.send_message(entry.tg_user_id,&format!("{}\n请在 {} 天内私聊本群机器人发送「体验报告」提交。",prompt,due_days),Some("HTML"),None,None,None).await;
    Ok(())
}

pub fn sort_entries_by_score(entries: &mut [LotteryEntry], scores: &HashMap<i64, i64>) {
    entries.sort_by(|a, b| {
        let sa = scores.get(&a.tg_user_id).copied().unwrap_or(0);
        let sb = scores.get(&b.tg_user_id).copied().unwrap_or(0);
        sb.cmp(&sa).then_with(|| a.created_at.cmp(&b.created_at))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrollment_command_is_exact_and_backwards_compatible() {
        assert!(serde_json::from_str::<crate::models::LotteryConditions>("{}").unwrap().join_command.is_empty());
        assert_eq!(normalize_join_command(" /JOIN_1 ").unwrap(),"/join_1");
        assert_eq!(normalize_join_command(" 幸运报名 ").unwrap(),"幸运报名");
        assert_eq!(normalize_join_command(" ").unwrap(),"");
        for command in ["/","/签到","/join@bot","join now","🎉","报名!","/a b"] {
            assert!(normalize_join_command(command).is_err(),"{command}");
        }
        assert!(normalize_join_command(&"a".repeat(33)).is_err());
    }

    fn redemption_test_bot() -> BotRecord {
        BotRecord {
            id: "bot-1".into(), owner_user_id: "owner".into(), name: "TegetBot".into(),
            username: "ExampleBot".into(), tg_bot_id: 777, token_encrypted: String::new(),
            webhook_secret: String::new(), webhook_url: String::new(), mode: "webhook".into(),
            is_active: true, last_error: None, created_at: 1, updated_at: 1,
        }
    }

    fn redemption_test_message(text: &str, reply_bot_id: Option<i64>, reply_chat_id: i64, chat_type: &str) -> Message {
        let mut value = serde_json::json!({
            "message_id": 10,
            "chat": {"id": -1001, "type": chat_type, "is_forum": false},
            "date": 1,
            "text": text
        });
        if let Some(bot_id) = reply_bot_id {
            value["reply_to_message"] = serde_json::json!({
                "message_id": 7,
                "chat": {"id": reply_chat_id, "type": chat_type, "is_forum": false},
                "date": 1,
                "from": {"id": bot_id, "is_bot": true, "first_name": "TegetBot"}
            });
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn group_redemption_accepts_hx_and_reply_to_this_bot_only() {
        let bot = redemption_test_bot();
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("/hx 1234", None, -1001, "supergroup"), &bot),
            Some("1234".into())
        );
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("/hx@ExampleBot 9876", None, -1001, "supergroup"), &bot),
            Some("9876".into())
        );
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("/hx@OtherBot 1234", None, -1001, "supergroup"), &bot),
            None
        );
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("核销 1234", Some(777), -1001, "supergroup"), &bot),
            Some("1234".into())
        );
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("核销 1234", Some(778), -1001, "supergroup"), &bot),
            None
        );
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("核销 1234", Some(777), -1002, "supergroup"), &bot),
            None
        );
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("核销 1234", None, -1001, "supergroup"), &bot),
            None
        );
        assert_eq!(
            parse_group_redeem_request(&redemption_test_message("/hx 1234", None, -1001, "private"), &bot),
            None
        );
    }

    fn mk_entry(uid: i64, ts: i64) -> LotteryEntry {
        LotteryEntry {
            id: uid.to_string(),
            lottery_id: "l1".into(),
            tg_user_id: uid,
            username: format!("u{uid}"),
            display_name: format!("User {uid}"),
            is_winner: false,
            prize_name: String::new(),
            redeem_code: String::new(),
            redeem_status: String::new(),
            redeemed_by: String::new(),
            redeemed_at: None,
            redeem_code_expires_at: None,
            created_at: ts,
        }
    }

    #[test]
    fn test_rank_lottery_sorting() {
        let mut entries = vec![mk_entry(1, 100), mk_entry(2, 101), mk_entry(3, 102)];
        let mut scores = HashMap::new();
        scores.insert(1, 10);
        scores.insert(2, 50);
        scores.insert(3, 50);
        sort_entries_by_score(&mut entries, &scores);
        assert_eq!(entries[0].tg_user_id, 2); // highest score, earliest tie-break
        assert_eq!(entries[1].tg_user_id, 3);
        assert_eq!(entries[2].tg_user_id, 1);
    }

    #[test]
    fn test_silent_blacklist_parser() {
        let bl = parse_blacklist("1001, 1002，1003\n1004");
        assert!(bl.contains(&1001));
        assert!(bl.contains(&1003));
        assert!(bl.contains(&1004));
        assert!(!bl.contains(&9999));
    }

    #[test]
    fn test_draw_lock_reentrancy_guard() {
        let _g1 = acquire_draw_lock("lot_test_lock").expect("first lock should succeed");
        assert!(acquire_draw_lock("lot_test_lock").is_err(), "concurrent lock must fail");
    }
}
