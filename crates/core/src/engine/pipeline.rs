use crate::engine::moderation::{apply_warn, is_group_admin};
use crate::error::AppResult;
use crate::models::{
    AntiFloodConfig, AutoReplyRule, BotRecord, GroupMember, GroupRecord, LangWhitelistConfig,
    NicknameFilterConfig, ReportLog, ScheduledJob, ValidMessageConfig,
};
use crate::state::AppState;
use crate::telegram::{
    escape_html, InlineKeyboardButton, InlineKeyboardMarkup, Message, TelegramClient,
    User as TgUser,
};
use chrono::Utc;
use regex::Regex;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

// In-memory sliding windows for Anti-Flood & Anti-Raid (zero external dependency, works in Docker & WASM)
static FLOOD_WINDOW: OnceLock<Mutex<HashMap<(i64, i64), VecDeque<i64>>>> = OnceLock::new();
static RAID_WINDOW: OnceLock<Mutex<HashMap<i64, VecDeque<i64>>>> = OnceLock::new();

/// Parse human duration like "10m", "2h", "7d", "30s" into seconds.
pub fn parse_duration_secs(input: &str) -> Option<i64> {
    let s = input.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<i64>() {
        return Some(n * 60); // bare number defaults to minutes
    }
    let (num_part, unit) = s.split_at(s.len() - 1);
    let n: i64 = num_part.parse().ok()?;
    if n <= 0 {
        return None;
    }
    match unit {
        "s" => Some(n),
        "m" => Some(n * 60),
        "h" => Some(n * 3600),
        "d" => Some(n * 86400),
        _ => None,
    }
}

/// Anti-Raid check: returns true if group is currently under raid (>= threshold joins in 10s).
pub fn record_join_and_check_raid(chat_id: i64, threshold: i64, now: i64) -> bool {
    if threshold <= 0 {
        return false;
    }
    let map = RAID_WINDOW.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    let q = guard.entry(chat_id).or_default();
    while let Some(&ts) = q.front() {
        if now - ts > 10 {
            q.pop_front();
        } else {
            break;
        }
    }
    q.push_back(now);
    (q.len() as i64) >= threshold
}

/// M1-02: Pure nickname filter check (returns Some(reason) if blocked).
pub fn evaluate_nickname_filter(user: &TgUser, cfg: &NicknameFilterConfig) -> Option<String> {
    if !cfg.enabled || user.is_bot {
        return None;
    }
    if cfg.block_no_username && user.username.as_deref().unwrap_or("").trim().is_empty() {
        return Some("未设置 Telegram 用户名".into());
    }

    let combined = format!(
        "{} {} {}",
        user.first_name,
        user.last_name.as_deref().unwrap_or(""),
        user.username.as_deref().unwrap_or("")
    );
    let lower = combined.to_lowercase();

    if cfg.block_links_in_name
        && (lower.contains("http://")
            || lower.contains("https://")
            || lower.contains("t.me/")
            || lower.contains(".com")
            || lower.contains(".cn"))
    {
        return Some("昵称包含违规链接".into());
    }

    for kw in cfg
        .block_keywords
        .split(|c| c == ',' || c == '，' || c == '\n')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
    {
        if lower.contains(&kw) {
            return Some(format!("昵称命中黑名单关键词：{kw}"));
        }
    }

    if !cfg.block_regex.trim().is_empty() {
        if let Ok(re) = Regex::new(cfg.block_regex.trim()) {
            if re.is_match(&combined) {
                return Some("昵称命中正则风控规则".into());
            }
        }
    }
    None
}

/// M1-02: Execute nickname filter before verification. Returns true if intercepted.
pub async fn run_nickname_filter(
    group: &GroupRecord,
    tg: &TelegramClient,
    user: &TgUser,
) -> AppResult<bool> {
    let Some(_reason) = evaluate_nickname_filter(user, &group.settings.nickname_filter) else {
        return Ok(false);
    };
    let now = Utc::now().timestamp();
    match group.settings.nickname_filter.action.as_str() {
        "ban" => {
            let _ = tg.ban_chat_member(group.tg_chat_id, user.id, None).await;
        }
        "mute" => {
            let _ = tg
                .restrict_chat_member(group.tg_chat_id, user.id, false, None)
                .await;
        }
        _ => {
            // kick
            let _ = tg
                .ban_chat_member(group.tg_chat_id, user.id, Some(now + 60))
                .await;
            let _ = tg.unban_chat_member(group.tg_chat_id, user.id, true).await;
        }
    }
    Ok(true)
}

/// M2-01: Pure valid message evaluator.
pub fn is_valid_message(msg: &Message, cfg: &ValidMessageConfig) -> bool {
    if cfg.exclude_forwards
        && (msg.forward_origin.is_some()
            || msg.forward_from.is_some()
            || msg.forward_from_chat.is_some())
    {
        return false;
    }
    let text = msg
        .text
        .as_deref()
        .or(msg.caption.as_deref())
        .unwrap_or("")
        .trim();
    if text.is_empty() {
        return false;
    }
    if cfg.exclude_commands && text.starts_with('/') {
        return false;
    }
    if cfg.exclude_pure_emoji {
        let non_emoji_count = text
            .chars()
            .filter(|c| !c.is_whitespace() && (c.is_alphanumeric() || is_cjk(*c)))
            .count() as i64;
        if non_emoji_count < cfg.min_chars.max(1) {
            return false;
        }
    } else if (text.chars().count() as i64) < cfg.min_chars.max(1) {
        return false;
    }
    true
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3040..=0x30FF | 0xAC00..=0xD7AF)
}

/// M2-06: Pure language whitelist check. Returns true if text violates whitelist.
pub fn violates_language_whitelist(text: &str, cfg: &LangWhitelistConfig) -> bool {
    if !cfg.enabled || cfg.allowed_scripts.is_empty() {
        return false;
    }
    // Strip URLs and @mentions first
    let cleaned: String = text
        .split_whitespace()
        .filter(|tok| {
            !tok.starts_with("http://")
                && !tok.starts_with("https://")
                && !tok.starts_with('@')
                && !tok.starts_with("t.me/")
        })
        .collect::<Vec<_>>()
        .join(" ");

    let allow_zh = cfg.allowed_scripts.iter().any(|s| s == "zh");
    let allow_en = cfg.allowed_scripts.iter().any(|s| s == "en");
    let allow_digit = cfg.allowed_scripts.iter().any(|s| s == "digit");
    let allow_ja = cfg.allowed_scripts.iter().any(|s| s == "ja");
    let allow_ko = cfg.allowed_scripts.iter().any(|s| s == "ko");

    let mut total_alpha = 0usize;
    let mut disallowed = 0usize;

    for ch in cleaned.chars() {
        if !ch.is_alphanumeric() {
            continue;
        }
        total_alpha += 1;
        let cp = ch as u32;
        let ok = (allow_zh && matches!(cp, 0x4E00..=0x9FFF | 0x3400..=0x4DBF))
            || (allow_en && ch.is_ascii_alphabetic())
            || (allow_digit && ch.is_ascii_digit())
            || (allow_ja && matches!(cp, 0x3040..=0x30FF))
            || (allow_ko && matches!(cp, 0xAC00..=0xD7AF));
        if !ok {
            disallowed += 1;
        }
    }

    total_alpha >= 4 && (disallowed * 100 / total_alpha) > 30
}

/// M2-12: Anti-flood sliding window + text length check.
pub fn check_anti_flood_trigger(
    chat_id: i64,
    user_id: i64,
    text_len: usize,
    cfg: &AntiFloodConfig,
    now: i64,
) -> Option<&'static str> {
    if !cfg.enabled {
        return None;
    }
    if cfg.max_text_length > 0 && (text_len as i64) > cfg.max_text_length {
        return Some("消息过长触发防刷屏");
    }
    let window = cfg.window_secs.max(2);
    let max_msgs = cfg.max_messages.max(2);
    let map = FLOOD_WINDOW.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    let q = guard.entry((chat_id, user_id)).or_default();
    while let Some(&ts) = q.front() {
        if now - ts >= window {
            q.pop_front();
        } else {
            break;
        }
    }
    q.push_back(now);
    if (q.len() as i64) > max_msgs {
        return Some("短时间高频刷屏");
    }
    None
}

/// M2-12: Middleware execution. Returns true if message was intercepted.
pub async fn run_anti_flood_middleware(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &mut GroupMember,
) -> AppResult<bool> {
    if !group.settings.anti_flood.enabled
        || member.is_whitelisted
        || is_group_admin(tg, group.tg_chat_id, sender.id).await
    {
        return Ok(false);
    }
    let text = msg.text.as_deref().or(msg.caption.as_deref()).unwrap_or("");
    let now = Utc::now().timestamp();
    let Some(reason) = check_anti_flood_trigger(
        group.tg_chat_id,
        sender.id,
        text.chars().count(),
        &group.settings.anti_flood,
        now,
    ) else {
        return Ok(false);
    };

    let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
    match group.settings.anti_flood.action.as_str() {
        "warn" => {
            apply_warn(
                state,
                group,
                tg,
                sender.id,
                &sender.mention_html(),
                reason,
                "AntiFlood",
                msg.message_thread_id,
            )
            .await?;
        }
        "ban" => {
            let _ = tg.ban_chat_member(group.tg_chat_id, sender.id, None).await;
            member.is_banned = true;
            member.updated_at = now;
            state.storage.update_member(member).await?;
        }
        "mute" => {
            let secs = group.settings.anti_flood.mute_seconds.max(60);
            let _ = tg
                .restrict_chat_member(group.tg_chat_id, sender.id, false, Some(now + secs))
                .await;
            member.is_muted = true;
            member.updated_at = now;
            state.storage.update_member(member).await?;
        }
        _ => {}
    }
    Ok(true)
}

/// M2-05: ForceSub middleware. Returns true if user has not subscribed and message was deleted.
pub async fn run_force_sub_middleware(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &GroupMember,
) -> AppResult<bool> {
    let cfg = &group.settings.force_sub;
    if !cfg.enabled
        || cfg.required_chats.is_empty()
        || member.is_whitelisted
        || is_group_admin(tg, group.tg_chat_id, sender.id).await
    {
        return Ok(false);
    }

    let mut missing_btns: Vec<Vec<InlineKeyboardButton>> = Vec::new();
    let mut missing_names: Vec<String> = Vec::new();

    for rc in &cfg.required_chats {
        let joined = match tg.get_chat_member(rc.chat_id, sender.id).await {
            Ok(cm) => matches!(
                cm.status.as_str(),
                "creator" | "administrator" | "member" | "restricted"
            ),
            Err(_) => false,
        };
        if !joined {
            let title = if rc.title.is_empty() {
                rc.chat_id.to_string()
            } else {
                rc.title.clone()
            };
            missing_names.push(escape_html(&title));
            if !rc.invite_link.is_empty() {
                missing_btns.push(vec![InlineKeyboardButton {
                    text: format!("📢 点击关注：{title}"),
                    url: Some(rc.invite_link.clone()),
                    callback_data: None,
                }]);
            }
        }
    }

    if missing_names.is_empty() {
        return Ok(false);
    }

    let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
    let prompt = format!(
        "🔒 {}，发言前请先关注/加入以下频道或群组：\n• {}",
        sender.mention_html(),
        missing_names.join("\n• ")
    );
    let kb = if missing_btns.is_empty() {
        None
    } else {
        Some(InlineKeyboardMarkup {
            inline_keyboard: missing_btns,
        })
    };

    if let Ok(sent) = tg
        .send_message(
            group.tg_chat_id,
            &prompt,
            Some("HTML"),
            kb,
            None,
            msg.message_thread_id,
        )
        .await
    {
        if cfg.prompt_delete_secs > 0 {
            let now = Utc::now().timestamp();
            let _ = state
                .storage
                .enqueue_job(&ScheduledJob {
                    id: Uuid::new_v4().to_string(),
                    job_type: "delete_message".into(),
                    payload_json: json!({
                        "bot_id": bot.id,
                        "chat_id": group.tg_chat_id,
                        "message_id": sent.message_id,
                    })
                    .to_string(),
                    run_at: now + cfg.prompt_delete_secs,
                    status: "pending".into(),
                    last_error: None,
                    created_at: now,
                })
                .await;
        }
    }
    Ok(true)
}

/// M2-06: Language whitelist middleware. Returns true if intercepted.
pub async fn run_lang_whitelist_middleware(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &mut GroupMember,
) -> AppResult<bool> {
    if !group.settings.lang_whitelist.enabled
        || member.is_whitelisted
        || is_group_admin(tg, group.tg_chat_id, sender.id).await
    {
        return Ok(false);
    }
    let text = msg.text.as_deref().or(msg.caption.as_deref()).unwrap_or("");
    if !violates_language_whitelist(text, &group.settings.lang_whitelist) {
        return Ok(false);
    }

    let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
    let now = Utc::now().timestamp();
    match group.settings.lang_whitelist.action.as_str() {
        "warn" => {
            apply_warn(
                state,
                group,
                tg,
                sender.id,
                &sender.mention_html(),
                "消息包含未允许的语种",
                "LangFilter",
                msg.message_thread_id,
            )
            .await?;
        }
        "mute" => {
            let _ = tg
                .restrict_chat_member(group.tg_chat_id, sender.id, false, Some(now + 600))
                .await;
            member.is_muted = true;
            member.updated_at = now;
            state.storage.update_member(member).await?;
        }
        _ => {}
    }
    Ok(true)
}

/// M3-03: Pure auto-reply rule matcher.
pub fn match_auto_reply<'a>(text: &str, rules: &'a [AutoReplyRule]) -> Option<&'a AutoReplyRule> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    for rule in rules.iter().filter(|r| r.is_active) {
        let kw = rule.keyword.trim();
        if kw.is_empty() {
            continue;
        }
        let hit = match rule.match_type.as_str() {
            "exact" => lower == kw.to_lowercase(),
            "prefix" => lower.starts_with(&kw.to_lowercase()),
            "regex" => Regex::new(kw).map(|re| re.is_match(trimmed)).unwrap_or(false),
            _ => lower.contains(&kw.to_lowercase()), // contains
        };
        if hit {
            return Some(rule);
        }
    }
    None
}

/// M3-03: Auto-reply engine execution.
pub async fn run_auto_reply_engine(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
) -> AppResult<bool> {
    let text = msg.text.as_deref().unwrap_or("");
    let rules = state.storage.list_auto_replies(&group.id).await?;
    let Some(rule) = match_auto_reply(text, &rules) else {
        return Ok(false);
    };

    if rule.delete_trigger {
        let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
    }

    let reply = rule
        .reply_text
        .replace("{user}", &sender.mention_html())
        .replace("{group}", &escape_html(&group.title));
    let reply_to = if rule.delete_trigger {
        None
    } else {
        Some(msg.message_id)
    };

    if let Ok(sent) = tg
        .send_message(
            group.tg_chat_id,
            &reply,
            Some("HTML"),
            None,
            reply_to,
            msg.message_thread_id,
        )
        .await
    {
        if rule.delete_after_secs > 0 {
            let now = Utc::now().timestamp();
            let _ = state
                .storage
                .enqueue_job(&ScheduledJob {
                    id: Uuid::new_v4().to_string(),
                    job_type: "delete_message".into(),
                    payload_json: json!({
                        "bot_id": bot.id,
                        "chat_id": group.tg_chat_id,
                        "message_id": sent.message_id,
                    })
                    .to_string(),
                    run_at: now + rule.delete_after_secs,
                    status: "pending".into(),
                    last_error: None,
                    created_at: now,
                })
                .await;
        }
    }
    Ok(true)
}

/// M2-02: Group member `/report` or `@admin` handler.
pub async fn handle_report_command(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    reason: &str,
) -> AppResult<()> {
    if !group.settings.report.enabled {
        return Ok(());
    }
    let Some(target_msg) = msg.reply_to_message.as_ref() else {
        let _ = tg
            .send_message(
                group.tg_chat_id,
                "ℹ️ 请回复需要举报的违规消息并发送 <code>/report [理由]</code>。",
                Some("HTML"),
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    };
    let target_user = target_msg.from.as_ref();
    let target_uid = target_user.map(|u| u.id).unwrap_or(0);

    let count = state
        .storage
        .add_report_log(&ReportLog {
            id: Uuid::new_v4().to_string(),
            group_id: group.id.clone(),
            tg_chat_id: group.tg_chat_id,
            target_msg_id: target_msg.message_id,
            target_user_id: target_uid,
            reporter_user_id: sender.id,
            reason: reason.trim().to_string(),
            status: "open".into(),
            created_at: Utc::now().timestamp(),
        })
        .await?;

    let mut auto_del_note = String::new();
    if group.settings.report.auto_delete_threshold > 0
        && count >= group.settings.report.auto_delete_threshold
    {
        let _ = tg.delete_message(group.tg_chat_id, target_msg.message_id).await;
        auto_del_note = "\n🧹 举报人数已达阈值，已自动临时撤回该消息。".to_string();
    }

    let _ = tg
        .send_message(
            group.tg_chat_id,
            &format!(
                "🚨 已收到举报（当前累计 <b>{}</b> 人举报），管理员将尽快核实处理。{}",
                count, auto_del_note
            ),
            Some("HTML"),
            None,
            Some(msg.message_id),
            msg.message_thread_id,
        )
        .await;

    if let Some(log_chat) = group.settings.report.admin_log_chat_id {
        let target_label = target_user
            .map(|u| u.mention_html())
            .unwrap_or_else(|| target_uid.to_string());
        let alert = format!(
            "🚨 <b>收到群聊举报</b>\n\n群组：<b>{}</b>\n举报人：{}\n被举报人：{}\n理由：{}\n累计举报人数：<b>{}</b>",
            escape_html(&group.title),
            sender.mention_html(),
            target_label,
            escape_html(if reason.trim().is_empty() { "未填写" } else { reason.trim() }),
            count
        );
        let _ = tg.send_message(log_chat, &alert, Some("HTML"), None, None, None).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::Chat;

    fn sample_user(first: &str, username: Option<&str>) -> TgUser {
        TgUser {
            id: 1001,
            is_bot: false,
            first_name: first.to_string(),
            last_name: None,
            username: username.map(|s| s.to_string()),
        }
    }

    fn sample_msg(text: &str) -> Message {
        Message {
            message_id: 1,
            message_thread_id: None,
            from: Some(sample_user("Alice", Some("alice"))),
            chat: Chat {
                id: -100123,
                chat_type: "supergroup".into(),
                title: Some("Test".into()),
                username: None,
                is_forum: false,
            },
            date: 1700000000,
            text: Some(text.to_string()),
            caption: None,
            reply_to_message: None,
            new_chat_members: None,
            left_chat_member: None,
            migrate_to_chat_id: None,
            migrate_from_chat_id: None,
            forward_origin: None,
            forward_from: None,
            forward_from_chat: None,
            via_bot: None,
            sender_chat: None,
            is_automatic_forward: false,
            entities: None,
        }
    }

    #[test]
    fn test_parse_duration_secs() {
        assert_eq!(parse_duration_secs("30s"), Some(30));
        assert_eq!(parse_duration_secs("10m"), Some(600));
        assert_eq!(parse_duration_secs("2h"), Some(7200));
        assert_eq!(parse_duration_secs("7d"), Some(604800));
        assert_eq!(parse_duration_secs("15"), Some(900));
        assert_eq!(parse_duration_secs("bad"), None);
    }

    #[test]
    fn test_nickname_filter() {
        let cfg = NicknameFilterConfig {
            enabled: true,
            block_keywords: "博彩,刷单".into(),
            block_regex: String::new(),
            block_no_username: true,
            block_links_in_name: true,
            action: "kick".into(),
        };
        assert!(evaluate_nickname_filter(&sample_user("正常用户", None), &cfg).is_some());
        assert!(evaluate_nickname_filter(&sample_user("专业刷单", Some("u1")), &cfg).is_some());
        assert!(evaluate_nickname_filter(&sample_user("visit t.me/abc", Some("u2")), &cfg).is_some());
        assert!(evaluate_nickname_filter(&sample_user("正常群友", Some("gooduser")), &cfg).is_none());
    }

    #[test]
    fn test_valid_message() {
        let cfg = ValidMessageConfig::default();
        assert!(!is_valid_message(&sample_msg("/help"), &cfg));
        assert!(!is_valid_message(&sample_msg("😀😀😀"), &cfg));
        assert!(!is_valid_message(&sample_msg("好"), &cfg));
        assert!(is_valid_message(&sample_msg("今天天气真不错"), &cfg));
    }

    #[test]
    fn test_language_whitelist() {
        let cfg = LangWhitelistConfig {
            enabled: true,
            allowed_scripts: vec!["zh".into(), "en".into(), "digit".into()],
            action: "delete".into(),
        };
        assert!(!violates_language_whitelist("大家好 hello 123 https://t.me/test", &cfg));
        assert!(violates_language_whitelist("مرحبا بكم في المجموعة", &cfg));
        assert!(violates_language_whitelist("Привет всем участникам", &cfg));
    }

    #[test]
    fn test_auto_reply_matcher() {
        let rules = vec![
            AutoReplyRule {
                id: "1".into(),
                group_id: "g1".into(),
                keyword: "官网".into(),
                match_type: "contains".into(),
                reply_text: "https://example.com".into(),
                delete_trigger: false,
                delete_after_secs: 0,
                cooldown_secs: 10,
                priority: 10,
                is_active: true,
                created_at: 0,
            },
            AutoReplyRule {
                id: "2".into(),
                group_id: "g1".into(),
                keyword: "价格".into(),
                match_type: "exact".into(),
                reply_text: "99元".into(),
                delete_trigger: false,
                delete_after_secs: 0,
                cooldown_secs: 10,
                priority: 5,
                is_active: true,
                created_at: 0,
            },
        ];
        assert_eq!(match_auto_reply("请问官网是什么", &rules).map(|r| r.id.as_str()), Some("1"));
        assert_eq!(match_auto_reply("价格", &rules).map(|r| r.id.as_str()), Some("2"));
        assert!(match_auto_reply("价格是多少", &rules).is_none());
    }
}
