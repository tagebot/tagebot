use crate::engine::invite::normalize_tg_until_date;
use crate::error::AppResult;
use crate::models::{AuditLog, GroupMember, GroupRecord};
use crate::state::AppState;
use crate::telegram::{escape_html, ChatMember, Message, TelegramClient, User as TgUser};
use chrono::Utc;
use regex::Regex;
use uuid::Uuid;

pub async fn is_group_admin(tg: &TelegramClient, chat_id: i64, user_id: i64) -> bool {
    match tg.get_chat_member(chat_id, user_id).await {
        Ok(cm) => cm.status == "creator" || cm.status == "administrator",
        Err(_) => false,
    }
}

fn admin_has_permission(member: &ChatMember, cmd: &str) -> bool {
    if member.status == "creator" {
        return true;
    }
    if member.status != "administrator" {
        return false;
    }
    let restrict = matches!(cmd, "/warn" | "/mute" | "/unmute" | "/kick" | "/ban" | "/dban" | "/unban");
    (!restrict || member.can_restrict_members)
        && (cmd != "/dban" || member.can_delete_messages)
}

/// A replied-to channel/anonymous sender must never be treated as a user.
/// For an explicit ID, return the rest separately so the ID is not used as a duration.
fn resolve_admin_target<'a>(msg: &Message, args: &'a str) -> Option<(i64, String, &'a str)> {
    if let Some(reply) = msg.reply_to_message.as_ref() {
        if reply.sender_chat.is_some() || reply.chat.id != msg.chat.id {
            return None;
        }
        let user = reply.from.as_ref().filter(|u| u.id > 0)?;
        return Some((user.id, user.mention_html(), args.trim()));
    }
    let args = args.trim();
    let split = args.find(char::is_whitespace).unwrap_or(args.len());
    let uid = args[..split].parse::<i64>().ok().filter(|uid| *uid > 0)?;
    Some((uid, format!("<code>{uid}</code>"), args[split..].trim()))
}

/// Reject invalid, overflowed, and Telegram-permanent durations explicitly.
fn admin_duration(args: &str, default: Option<i64>) -> Option<Option<i64>> {
    let Some(token) = args.split_whitespace().next() else { return Some(default) };
    let lower = token.to_ascii_lowercase();
    let (number, multiplier) = if let Some(n) = lower.strip_suffix('s') { (n, 1_i64) }
        else if let Some(n) = lower.strip_suffix('m') { (n, 60) }
        else if let Some(n) = lower.strip_suffix('h') { (n, 3600) }
        else if let Some(n) = lower.strip_suffix('d') { (n, 86400) }
        else { (lower.as_str(), 60) };
    let secs = number.parse::<i64>().ok()?.checked_mul(multiplier)?;
    // Telegram interprets very short or very long restrictions as permanent;
    // leave margin for delivery latency and clock differences.
    if !(60..=365 * 86400).contains(&secs) { return None; }
    Some(Some(secs))
}

async fn admin_feedback(tg: &TelegramClient, group: &GroupRecord, msg: &Message, text: &str) {
    crate::engine::admin_feedback::send_result(tg,group,msg,text).await;
}

async fn telegram_action_succeeded(tg: &TelegramClient, group: &GroupRecord, msg: &Message, result: AppResult<bool>) -> bool {
    if matches!(result, Ok(true)) {
        true
    } else {
        admin_feedback(tg, group, msg, "❌ Telegram 操作失败，请检查机器人权限和目标状态。").await;
        false
    }
}

async fn persist_action_state(
    state: &AppState, group: &GroupRecord, tg: &TelegramClient, msg: &Message,
    target_id: i64, muted: Option<bool>, banned: Option<bool>, now: i64,
) -> AppResult<()> {
    let result: AppResult<()> = async {
        if let Some(mut member) = state.storage.get_member(&group.id, target_id).await? {
            if let Some(value) = muted { member.is_muted = value; }
            if let Some(value) = banned { member.is_banned = value; }
            member.updated_at = now;
            state.storage.update_member(&member).await?;
        }
        Ok(())
    }.await;
    if result.is_err() {
        admin_feedback(tg, group, msg, "⚠️ Telegram 操作已执行，但后台状态同步失败，请检查记录。").await;
    }
    result
}

async fn audit_admin_action(
    state: &AppState, group: &GroupRecord, sender: Option<&TgUser>,
    target_id: i64, action: &str, outcome: &str, now: i64,
) {
    let event = AuditLog {
        id: Uuid::new_v4().to_string(), user_id: None, username: sender.map_or_else(||"Telegram 匿名管理员".into(),|user|user.display_name()),
        action: format!("telegram.admin.{}", action.trim_start_matches('/')),
        target_type: "group_member".into(), target_id: format!("{}:{target_id}", group.id),
        detail: format!("operator_tg_id={} anonymous={} chat_id={} target_tg_id={} outcome={}", sender.map_or(0,|user|user.id), sender.is_none(), group.tg_chat_id, target_id, outcome),
        created_at: now,
    };
    if state.storage.add_audit_log(&event).await.is_err() {
        tracing::warn!(group_id = %group.id, operator_tg_id = sender.map_or(0,|user|user.id), target_tg_id = target_id, action, "Failed to persist Telegram moderation audit");
    }
}

/// Check message against link locks, forward locks, and custom keyword/regex filters.
/// Returns `true` if message was intercepted and should stop further processing.
pub async fn check_message_filters(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &mut GroupMember,
) -> AppResult<bool> {
    if member.is_whitelisted {
        return Ok(false);
    }

    let text = msg
        .text
        .as_deref()
        .or(msg.caption.as_deref())
        .unwrap_or("");

    // 1. Block forwards
    if group.settings.block_forwards
        && (msg.forward_origin.is_some()
            || msg.forward_from.is_some()
            || msg.forward_from_chat.is_some())
    {
        if is_group_admin(tg, group.tg_chat_id, sender.id).await { return Ok(false); }
        let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
        return Ok(true);
    }

    // 2. Block links
    if group.settings.block_links && contains_link(msg, text) {
        if is_group_admin(tg, group.tg_chat_id, sender.id).await { return Ok(false); }
        let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
        let _ = tg
            .send_message(
                group.tg_chat_id,
                &format!("🚫 {} 本群禁止发送外部链接。", sender.mention_html()),
                Some("HTML"),
                None,
                None,
                msg.message_thread_id,
            )
            .await;
        return Ok(true);
    }

    // 3. Custom keyword / regex filter rules
    let rules = state.storage.list_filter_rules(&group.id).await?;
    for rule in rules.into_iter().filter(|r| r.is_active) {
        let matched = if rule.is_regex {
            Regex::new(&rule.pattern)
                .map(|re| re.is_match(text))
                .unwrap_or(false)
        } else {
            !rule.pattern.is_empty()
                && text.to_lowercase().contains(&rule.pattern.to_lowercase())
        };

        if matched {
            if is_group_admin(tg, group.tg_chat_id, sender.id).await { return Ok(false); }
            let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
            let now = Utc::now().timestamp();
            match rule.action.as_str() {
                "warn" => {
                    apply_warn(
                        state,
                        group,
                        tg,
                        sender.id,
                        &sender.mention_html(),
                        &format!("触发过滤规则：{}", rule.name),
                        "AutoFilter",
                        msg.message_thread_id,
                        None,
                    )
                    .await?;
                }
                "mute" => {
                    let secs = rule.mute_seconds.max(60);
                    let _ = tg
                        .restrict_chat_member(group.tg_chat_id, sender.id, false, Some(now + secs))
                        .await;
                    member.is_muted = true;
                    member.updated_at = now;
                    state.storage.update_member(member).await?;
                }
                "kick" => {
                    let _ = tg
                        .ban_chat_member(group.tg_chat_id, sender.id, Some(now + 60))
                        .await;
                    let _ = tg.unban_chat_member(group.tg_chat_id, sender.id, true).await;
                }
                "ban" => {
                    let _ = tg.ban_chat_member(group.tg_chat_id, sender.id, None).await;
                    member.is_banned = true;
                    member.updated_at = now;
                    state.storage.update_member(member).await?;
                }
                _ => {} // delete only
            }

            if !rule.reply_text.trim().is_empty() {
                let reply = rule
                    .reply_text
                    .replace("{user}", &sender.mention_html())
                    .replace("{rule}", &escape_html(&rule.name));
                let _ = tg
                    .send_message(
                        group.tg_chat_id,
                        &reply,
                        Some("HTML"),
                        None,
                        None,
                        msg.message_thread_id,
                    )
                    .await;
            }
            return Ok(true);
        }
    }

    Ok(false)
}

pub(crate) fn contains_link(msg: &Message, text: &str) -> bool {
    if let Some(entities) = &msg.entities {
        if entities
            .iter()
            .any(|e| e.entity_type == "url" || e.entity_type == "text_link")
        {
            return true;
        }
    }
    let lower = text.to_lowercase();
    lower.contains("http://") || lower.contains("https://") || lower.contains("t.me/")
}

#[allow(clippy::too_many_arguments)]
pub async fn apply_warn(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    target_tg_id: i64,
    target_mention: &str,
    reason: &str,
    operator: &str,
    thread_id: Option<i64>,
    feedback_message: Option<&Message>,
) -> AppResult<()> {
    let now = Utc::now().timestamp();
    state
        .storage
        .add_warn_record(&group.id, target_tg_id, reason, operator, now)
        .await?;

    let mut member = match state.storage.get_member(&group.id, target_tg_id).await? {
        Some(m) => m,
        None => {
            if let Some(msg)=feedback_message {
                admin_feedback(tg,group,msg,"⚠️ 警告记录已写入，但未找到群成员档案，请在后台核对。").await;
            }
            return Ok(());
        },
    };
    member.warns_count += 1;
    member.updated_at = now;

    let mut extra_action = String::new();
    if group.settings.warn_ban_threshold > 0 && member.warns_count >= group.settings.warn_ban_threshold {
        if matches!(tg.ban_chat_member(group.tg_chat_id, target_tg_id, None).await, Ok(true)) {
            member.is_banned = true;
            extra_action = "\n🔨 警告次数达到封禁阈值，已自动封禁！".to_string();
        } else {
            extra_action = "\n⚠️ 自动封禁失败，请检查机器人权限。".to_string();
        }
    } else if group.settings.warn_mute_threshold > 0
        && member.warns_count >= group.settings.warn_mute_threshold
    {
        let secs = group.settings.warn_mute_seconds.max(60);
        if matches!(tg.restrict_chat_member(group.tg_chat_id, target_tg_id, false, Some(now + secs)).await, Ok(true)) {
            member.is_muted = true;
            extra_action = format!("\n🔇 警告次数达到阈值，已自动禁言 {} 分钟！", secs / 60);
        } else {
            extra_action = "\n⚠️ 自动禁言失败，请检查机器人权限。".to_string();
        }
    }

    state.storage.update_member(&member).await?;

    let msg_text = format!(
        "⚠️ {} 收到一次警告（当前累计：<b>{}</b> 次）\n原因：{}{}",
        target_mention,
        member.warns_count,
        escape_html(if reason.is_empty() { "违反群规" } else { reason }),
        extra_action
    );
    let sent = tg
        .send_message(group.tg_chat_id, &msg_text, Some("HTML"), None, None, thread_id)
        .await;
    if let (Err(error),Some(msg))=(sent,feedback_message) {
        tracing::warn!(group_id=%group.id,error=%error,"Administrator warning response failed");
        admin_feedback(tg,group,msg,&format!("⚠️ {} 收到警告，当前累计 {} 次。{}",member.display_name(),member.warns_count,extra_action)).await;
    }
    Ok(())
}

pub async fn handle_admin_command(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    cmd: &str,
    args: &str,
) -> AppResult<bool> {
    handle_admin_command_inner(state,group,tg,msg,Some(sender),cmd,args).await
}

pub async fn handle_anonymous_admin_command(state:&AppState,group:&GroupRecord,tg:&TelegramClient,msg:&Message,cmd:&str,args:&str)->AppResult<bool> {
    handle_admin_command_inner(state,group,tg,msg,None,cmd,args).await
}

async fn handle_admin_command_inner(
    state:&AppState,group:&GroupRecord,tg:&TelegramClient,msg:&Message,
    sender:Option<&TgUser>,cmd:&str,args:&str,
) -> AppResult<bool> {
    if !matches!(
        cmd,
        "/warn" | "/unwarn" | "/resetwarn" | "/mute" | "/unmute" | "/kick" | "/ban" | "/dban" | "/unban" | "/wl" | "/unwl" | "/info"
    ) {
        return Ok(false);
    }

    if !group.is_active || msg.chat.id != group.tg_chat_id || !matches!(msg.chat.chat_type.as_str(), "group" | "supergroup") {
        return Ok(true);
    }

    if let Some(sender)=sender {
        if sender.is_bot || sender.id <= 0 || msg.sender_chat.is_some() {
            admin_feedback(tg, group, msg, "❌ 无法确认管理员身份。").await;
            return Ok(true);
        }
        let admin = match tg.get_chat_member(group.tg_chat_id, sender.id).await {
            Ok(member) => member,
            Err(_) => {admin_feedback(tg, group, msg, "❌ 无法验证管理员身份，请稍后重试。").await;return Ok(true);}
        };
        if admin.user.id != sender.id || !admin_has_permission(&admin, cmd) {
            admin_feedback(tg, group, msg, "❌ 你没有执行此操作所需的群管理权限。").await;
            return Ok(true);
        }
    } else if !crate::engine::admin_group::is_anonymous_group_admin_message(msg) {
        return Ok(true);
    } else {
        let event=if msg.message_id>0 {format!("message:{}",msg.message_id)} else if let Some(id)=msg.extra.get("__tagebot_update_id").and_then(|v|v.as_i64()).filter(|id|*id>0) {format!("update:{id}")} else {
            admin_feedback(tg,group,msg,"❌ 无法确认命令唯一标识，未执行操作。").await;return Ok(true)
        };
        let claim=format!("anon-admin:{}:{}:{}",group.bot_id,group.id,event);
        match state.storage.claim_anonymous_admin_command(&claim,Utc::now().timestamp()).await {
            Ok(true)=>{}, Ok(false)=>return Ok(true),
            Err(error)=>{tracing::warn!(group_id=%group.id,error=%error,"Anonymous command could not be reserved");admin_feedback(tg,group,msg,"❌ 暂时无法安全处理此命令，请稍后重试。").await;return Ok(true)}
        }
    }
    if cmd == "/dban" && msg.reply_to_message.is_none() {
        admin_feedback(tg, group, msg, "ℹ️ 删除并封禁需回复目标用户的消息。").await;
        return Ok(true);
    }
    let Some((target_id, mut target_mention, action_args)) = resolve_admin_target(msg, args) else {
        admin_feedback(tg, group, msg, "ℹ️ 请回复本群的实名用户消息，或附上正数用户 ID；匿名/频道消息不能作为目标。").await;
        return Ok(true);
    };

    let mut target_display=msg.reply_to_message.as_ref().and_then(|reply|reply.from.as_ref())
        .map(|user|user.display_name()).unwrap_or_else(||"该成员".into());
    if target_display==target_id.to_string() {target_display="该成员".into();}
    if msg.reply_to_message.is_none() {
        target_mention = match tg.get_chat_member(group.tg_chat_id,target_id).await {
            Ok(member) if member.user.id==target_id && member.user.display_name()!=target_id.to_string() => {target_display=member.user.display_name();member.user.mention_html()},
            _ => "该成员".to_string(),
        };
    }

    let now = Utc::now().timestamp();
    match cmd {
        "/warn" => {
            apply_warn(
                state,
                group,
                tg,
                target_id,
                &target_mention,
                action_args,
                &sender.map_or_else(||"Telegram 匿名管理员".into(),|user|user.display_name()),
                msg.message_thread_id,
                Some(msg),
            )
            .await?;
            audit_admin_action(state, group, sender, target_id, cmd, "warning_recorded", now).await;
        }
        "/unwarn" | "/resetwarn" => {
            if let Some(mut m) = state.storage.get_member(&group.id, target_id).await? {
                m.warns_count = if cmd == "/resetwarn" {
                    0
                } else {
                    (m.warns_count - 1).max(0)
                };
                m.updated_at = now;
                state.storage.update_member(&m).await?;
                audit_admin_action(state, group, sender, target_id, cmd, "warning_updated", now).await;
                admin_feedback(tg,group,msg,&format!("✅ 已更新 {target_display} 的警告次数（当前：{} 次）。",m.warns_count)).await;
            } else {admin_feedback(tg,group,msg,"❌ 未找到目标成员的群档案。").await;}
        }
        "/mute" => {
            let Some(Some(secs)) = admin_duration(action_args, Some(3600)) else {
                admin_feedback(tg, group, msg, "❌ 禁言时长无效，请使用 10m、2h 或 7d（1 分钟至 365 天）。").await;
                return Ok(true);
            };
            let until = normalize_tg_until_date(now, Some(secs));
            if !telegram_action_succeeded(tg, group, msg, tg.restrict_chat_member(group.tg_chat_id, target_id, false, until).await).await {
                return Ok(true);
            }
            audit_admin_action(state, group, sender, target_id, cmd, "restricted", now).await;
            persist_action_state(state, group, tg, msg, target_id, Some(true), None, now).await?;
            admin_feedback(tg,group,msg,&format!("🔇 已禁言 {target_display} {} 分钟。",secs/60)).await;
        }
        "/unmute" => {
            if !telegram_action_succeeded(tg, group, msg, tg.restrict_chat_member(group.tg_chat_id, target_id, true, None).await).await {
                return Ok(true);
            }
            audit_admin_action(state, group, sender, target_id, cmd, "unrestricted", now).await;
            persist_action_state(state, group, tg, msg, target_id, Some(false), None, now).await?;
            admin_feedback(tg,group,msg,&format!("🔊 已解除 {target_display} 的禁言。")).await;
        }
        "/kick" => {
            if !telegram_action_succeeded(tg, group, msg, tg.ban_chat_member(group.tg_chat_id, target_id, Some(now + 60)).await).await {
                return Ok(true);
            }
            if !matches!(tg.unban_chat_member(group.tg_chat_id, target_id, true).await, Ok(true)) {
                audit_admin_action(state, group, sender, target_id, cmd, "removed_unban_failed", now).await;
                admin_feedback(tg, group, msg, "⚠️ 已移出用户，但解除临时封禁失败，请检查其封禁状态。").await;
                return Ok(true);
            }
            audit_admin_action(state, group, sender, target_id, cmd, "removed", now).await;
            admin_feedback(tg,group,msg,&format!("👢 已将 {target_display} 移出群组。")).await;
        }
        "/ban" | "/dban" => {
            let Some(dur) = admin_duration(action_args, None) else {
                admin_feedback(tg, group, msg, "❌ 封禁时长无效，请使用 10m、2h 或 7d（1 分钟至 365 天）。").await;
                return Ok(true);
            };
            let until = normalize_tg_until_date(now, dur);
            if !telegram_action_succeeded(tg, group, msg, tg.ban_chat_member(group.tg_chat_id, target_id, until).await).await {
                return Ok(true);
            }
            audit_admin_action(state, group, sender, target_id, cmd, "banned", now).await;
            persist_action_state(state, group, tg, msg, target_id, None, Some(true), now).await?;
            let dur_label = match dur {
                Some(s) if until.is_some() => format!("（时长 {} 分钟）", s / 60),
                _ => "（永久）".to_string(),
            };
            if cmd == "/dban" {
                if let Some(replied) = &msg.reply_to_message {
                    if matches!(tg.delete_message(group.tg_chat_id, replied.message_id).await, Ok(true)) {
                        audit_admin_action(state, group, sender, target_id, cmd, "message_deleted", now).await;
                    } else {
                        admin_feedback(tg, group, msg, "⚠️ 封禁成功，但删除消息失败，请检查机器人删除消息权限。").await;
                        return Ok(true);
                    }
                }
            }
            admin_feedback(tg,group,msg,&format!("🔨 已封禁 {target_display}{dur_label}。" )).await;
        }
        "/info" => {
            if let Some(m) = state.storage.get_member(&group.id, target_id).await? {
                let info = format!(
                    "📋 群成员档案\n\n用户：{}\n段位：{}\n💰 积分：{}\n📅 签到：{} 次（连签 {} 天）\n💬 有效发言：{} 条\n⚠️ 警告：{} 次 | 白名单：{}",
                    target_display,
                    group.settings.point_level(m.points).label,
                    m.points,
                    m.total_checkins,
                    m.checkin_streak,
                    m.message_count,
                    m.warns_count,
                    if m.is_whitelisted { "✅" } else { "❌" }
                );
                admin_feedback(tg,group,msg,&info).await;
            } else {admin_feedback(tg,group,msg,"❌ 未找到目标成员的群档案。").await;}
        }
        "/unban" => {
            if !telegram_action_succeeded(tg, group, msg, tg.unban_chat_member(group.tg_chat_id, target_id, true).await).await {
                return Ok(true);
            }
            audit_admin_action(state, group, sender, target_id, cmd, "unbanned", now).await;
            persist_action_state(state, group, tg, msg, target_id, None, Some(false), now).await?;
            admin_feedback(tg,group,msg,&format!("✅ 已解封 {target_display}。")).await;
        }
        "/wl" | "/unwl" => {
            let flag = cmd == "/wl";
            if let Some(mut m) = state.storage.get_member(&group.id, target_id).await? {
                m.is_whitelisted = flag;
                m.updated_at = now;
                state.storage.update_member(&m).await?;
                audit_admin_action(state, group, sender, target_id, cmd, "whitelist_updated", now).await;
            } else {
                admin_feedback(tg, group, msg, "❌ 未找到目标成员的群档案。").await;
                return Ok(true);
            }
            let label = if flag { "加入白名单" } else { "移出白名单" };
            admin_feedback(tg,group,msg,&format!("🛡️ 已将 {target_display} {label}。")).await;
        }
        _ => {}
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(reply: Option<serde_json::Value>) -> Message {
        serde_json::from_value(json!({
            "message_id": 10, "date": 1,
            "chat": {"id": -1001, "type": "supergroup"},
            "from": {"id": 1, "first_name": "Admin"},
            "reply_to_message": reply,
        })).unwrap()
    }

    fn reply(chat: i64, sender_chat: Option<i64>) -> serde_json::Value {
        json!({"message_id": 2, "date": 1,
            "chat": {"id": chat, "type": "supergroup"},
            "from": {"id": 98765, "first_name": "Member"},
            "sender_chat": sender_chat.map(|id| json!({"id":id, "type":"channel"})),
        })
    }

    #[test]
    fn administrator_rights_are_required_per_action() {
        let mut member: ChatMember = serde_json::from_value(json!({
            "status": "administrator", "user": {"id":1,"first_name":"Admin"}
        })).unwrap();
        assert!(admin_has_permission(&member, "/info"));
        assert!(!admin_has_permission(&member, "/ban"));
        assert!(!admin_has_permission(&member, "/warn"));
        member.can_restrict_members = true;
        assert!(admin_has_permission(&member, "/ban"));
        assert!(!admin_has_permission(&member, "/dban"));
        member.can_delete_messages = true;
        assert!(admin_has_permission(&member, "/dban"));
        member.status = "creator".into();
        member.can_restrict_members = false;
        member.can_delete_messages = false;
        assert!(admin_has_permission(&member, "/dban"));
        member.status = "member".into();
        assert!(!admin_has_permission(&member, "/info"));
    }

    #[test]
    fn explicit_user_id_is_not_treated_as_a_duration() {
        let msg = message(None);
        let (target, _, rest) = resolve_admin_target(&msg, "123456789").unwrap();
        assert_eq!(target, 123456789);
        assert_eq!(admin_duration(rest, None), Some(None));
        let (_, _, rest) = resolve_admin_target(&msg, "123456789 2h").unwrap();
        assert_eq!(admin_duration(rest, None), Some(Some(7200)));
        let (_, _, rest) = resolve_admin_target(&message(Some(reply(-1001, None))), "10m").unwrap();
        assert_eq!(admin_duration(rest, None), Some(Some(600)));
    }

    #[test]
    fn rejects_anonymous_or_cross_chat_targets_and_invalid_durations() {
        assert!(resolve_admin_target(&message(Some(reply(-1001, Some(-1001)))), "123").is_none());
        assert!(resolve_admin_target(&message(Some(reply(-2002, None))), "123").is_none());
        assert!(resolve_admin_target(&message(None), "-1002").is_none());
        for input in ["😀", "-5", "0", "10s", "366d", "999999999999999999999999d"] {
            assert_eq!(admin_duration(input, None), None, "{input}");
        }
        assert_eq!(admin_duration("", Some(3600)), Some(Some(3600)));
        assert_eq!(admin_duration("1m", None), Some(Some(60)));
        assert_eq!(admin_duration("365d", None), Some(Some(365 * 86400)));
    }
}
