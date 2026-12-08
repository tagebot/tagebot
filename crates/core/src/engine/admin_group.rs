//! Addressed group commands and auditable administrator point adjustments.

use chrono::Utc;

use crate::error::{AppError, AppResult};
use crate::models::{BotRecord, GroupRecord, PointsLedger};
use crate::state::AppState;
use crate::telegram::{Message, TelegramClient, User as TgUser};

/// Distinguish another bot's command from ordinary group text. The dispatcher
/// must not strip an @suffix before checking it against the receiving bot.
#[derive(Debug, PartialEq, Eq)]
pub enum ParsedGroupCommand {
    Command { command: String, args: String },
    OtherBot,
    NotCommand,
}

fn split_first(text: &str) -> (&str, &str) {
    let mut parts = text.trim().splitn(2, char::is_whitespace);
    (
        parts.next().unwrap_or(""),
        parts.next().unwrap_or("").trim(),
    )
}

fn bot_matches(mentioned: &str, username: &str) -> bool {
    let username = username.trim().trim_start_matches('@');
    !username.is_empty() && mentioned.eq_ignore_ascii_case(username)
}

fn points_alias(name: &str) -> Option<&'static str> {
    match name {
        "加分" | "加积分" | "增加积分" => Some("addpoints"),
        "减分" | "扣分" | "扣积分" | "减少积分" => Some("removepoints"),
        "查积分" => Some("checkpoints"),
        _ => None,
    }
}

fn reply_admin_alias(name:&str)->Option<&'static str> {
    match name {"封禁"=>Some("ban"),"解封"=>Some("unban"),"禁言"=>Some("mute"),"解除禁言"|"解禁"=>Some("unmute"),"踢出"=>Some("kick"),"警告"=>Some("warn"),"查询信息"=>Some("info"),_=>points_alias(name)}
}

/// Bare Chinese adjustments are accepted only as an explicit reply to a
/// member. Ordinary discussion mentioning points must never change a balance.
pub fn parse_group_message_command(msg: &Message, username: &str) -> ParsedGroupCommand {
    let text = msg.text.as_deref().unwrap_or("").trim();
    let parsed = parse_group_command(text, username);
    if parsed != ParsedGroupCommand::NotCommand || msg.reply_to_message.is_none() {
        return parsed;
    }
    let (name, args) = split_first(text);
    match reply_admin_alias(name) {
        Some(command) => ParsedGroupCommand::Command {
            command: format!("/{command}"), args: args.to_string(),
        },
        None => ParsedGroupCommand::NotCommand,
    }
}

fn looks_like_command(text: &str) -> bool {
    let (first, _) = split_first(text);
    first.starts_with('/') || points_alias(first).is_some()
        || matches!(
            first,
            "加积分"
                | "增加积分"
                | "扣积分"
                | "减少积分"
                | "封禁"
                | "解封"
                | "禁言"
                | "解除禁言"
                | "踢出"
                | "警告"
                | "查询信息"
                | "管理"
        )
        || matches!(
            first.to_ascii_lowercase().as_str(),
            "ban"
                | "dban"
                | "unban"
                | "mute"
                | "unmute"
                | "kick"
                | "warn"
                | "unwarn"
                | "resetwarn"
                | "wl"
                | "unwl"
                | "info"
                | "addpoints"
                | "removepoints"
                | "help"
                | "settings"
                | "panel"
                | "checkin"
                | "my"
                | "level"
                | "top"
                | "shop"
                | "report"
        )
}

/// Supports `/ban@ThisBot`, `@ThisBot /ban`, `@ThisBot ban`, and `/ban`.
/// A bot without a known username cannot safely accept explicitly addressed
/// commands until its username has been synchronized.
pub fn parse_group_command(text: &str, username: &str) -> ParsedGroupCommand {
    let (first, rest) = split_first(text);
    let (token, args, mentioned_prefix) = if let Some(mention) = first.strip_prefix('@') {
        if !bot_matches(mention, username) {
            return if looks_like_command(rest) {
                ParsedGroupCommand::OtherBot
            } else {
                ParsedGroupCommand::NotCommand
            };
        }
        let (command, args) = split_first(rest);
        if command.is_empty() {
            return ParsedGroupCommand::NotCommand;
        }
        (command, args, true)
    } else if first.starts_with('/') {
        (first, rest, false)
    } else {
        return ParsedGroupCommand::NotCommand;
    };

    let without_slash = match token.strip_prefix('/') {
        Some(command) => command,
        None if mentioned_prefix => token,
        None => return ParsedGroupCommand::NotCommand,
    };
    let mut pieces = without_slash.split('@');
    let name = pieces.next().unwrap_or("");
    if !mentioned_prefix && !name.is_ascii() && points_alias(name).is_none() {
        return ParsedGroupCommand::NotCommand;
    }
    let normalized = match name {
        "加分" | "加积分" | "增加积分" => "addpoints".to_string(),
        "减分" | "扣分" | "扣积分" | "减少积分" => "removepoints".to_string(),
        "封禁" => "ban".to_string(),
        "解封" => "unban".to_string(),
        "禁言" => "mute".to_string(),
        "解除禁言" | "解禁" => "unmute".to_string(),
        "踢出" => "kick".to_string(),
        "警告" => "warn".to_string(),
        "查询信息" => "info".to_string(),
        "管理" => "admin".to_string(),
        "查积分" => "checkpoints".to_string(),
        _ if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') => {
            name.to_ascii_lowercase()
        }
        _ => return ParsedGroupCommand::NotCommand,
    };
    if let Some(mention) = pieces.next() {
        if pieces.next().is_some() || !bot_matches(mention, username) {
            return ParsedGroupCommand::OtherBot;
        }
    }
    ParsedGroupCommand::Command {
        command: format!("/{normalized}"),
        args: args.to_string(),
    }
}

struct Adjustment {
    target_id: i64,
    delta: i64,
    reason: String,
}

/// Reply form: `/addpoints 20 [reason]`; explicit form:
/// `/addpoints 123456 20 [reason]`. /removepoints accepts a positive amount.
fn parse_adjustment(msg: &Message, command: &str, args: &str) -> Result<Adjustment, &'static str> {
    let (first, rest) = split_first(args);
    let (target_id, amount_text, reason) = if let Some(reply) = msg.reply_to_message.as_ref() {
        if reply.chat.id != msg.chat.id {
            return Err("只能操作当前群内的消息。");
        }
        if reply.sender_chat.is_some() {
            return Err("请回复真实群成员的消息，不能对频道或匿名身份操作。");
        }
        let target = reply
            .from
            .as_ref()
            .filter(|u| !u.is_bot)
            .ok_or("请回复真实群成员的消息。")?;
        (target.id, first, rest)
    } else {
        let id = first
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or("请回复目标用户消息，或提供目标用户数字 ID 和积分数。")?;
        let (amount, reason) = split_first(rest);
        (id, amount, reason)
    };
    let amount = amount_text
        .parse::<i64>()
        .map_err(|_| "请输入有效的积分整数。")?;
    let delta = if command == "/removepoints" {
        if amount <= 0 {
            return Err("扣除积分时请输入正整数。");
        }
        amount.checked_neg().ok_or("积分数超出范围。")?
    } else {
        if amount == 0 {
            return Err("积分变动不能为零。");
        }
        amount
    };
    if reason.chars().count() > 200 {
        return Err("操作原因不能超过 200 个字符。");
    }
    Ok(Adjustment {
        target_id,
        delta,
        reason: reason.to_string(),
    })
}

async fn reply(tg: &TelegramClient, group: &GroupRecord, msg: &Message, text: &str) {
    crate::engine::admin_feedback::send_result(tg,group,msg,text).await;
}

async fn reply_adjustment(state:&AppState,tg:&TelegramClient,group:&GroupRecord,msg:&Message,text:&str) {
    if let Some(sent)=crate::engine::admin_feedback::send_result(tg,group,msg,text).await {
        if let Err(error)=crate::engine::scheduler::schedule_message_deletion(state,&group.bot_id,&sent).await {
            tracing::warn!(group_id=%group.id,error=%error,"Could not schedule points feedback deletion");
        }
    }
}

/// Handles only point-adjustment commands; every attempt checks the sender's
/// current Telegram group role and the target's current membership.
pub async fn handle_admin_points(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    command: &str,
    args: &str,
) -> AppResult<bool> {
    if !matches!(command, "/addpoints" | "/removepoints") {
        return Ok(false);
    }
    if msg.sender_chat.is_some()
        || sender.is_bot
        || msg.from.as_ref().map(|u| u.id) != Some(sender.id)
        || !matches!(msg.chat.chat_type.as_str(), "group" | "supergroup")
        || msg.chat.id != group.tg_chat_id
        || group.bot_id != bot.id
        || !group.is_active
    {
        return Err(AppError::Forbidden("无法确认当前群组或操作人身份".into()));
    }
    match tg.get_chat_member(group.tg_chat_id, sender.id).await {
        Ok(role)
            if role.user.id == sender.id
                && !role.user.is_bot
                && (role.status == "creator" || role.status == "administrator") => {}
        Ok(_) => {
            reply(tg, group, msg, "❌ 仅本群管理员可调整积分。").await;
            return Ok(true);
        }
        Err(_) => {
            reply(
                tg,
                group,
                msg,
                "❌ 无法验证管理员身份，请检查机器人权限后重试。",
            )
            .await;
            return Ok(true);
        }
    }
    execute_points_adjustment(state, bot, group, tg, msg, command, args,
        &format!("Telegram 管理员 {}", sender.id)).await
}

/// Telegram identifies an anonymous administrator by the supergroup itself,
/// without identifying which administrator sent the message. The caller must
/// authenticate the webhook; never attribute the operation to the fake user.
pub async fn handle_anonymous_points(
    state: &AppState, bot: &BotRecord, group: &GroupRecord, tg: &TelegramClient,
    msg: &Message, command: &str, args: &str,
) -> AppResult<bool> {
    if !matches!(command, "/addpoints" | "/removepoints") { return Ok(false); }
    if !is_anonymous_group_admin_message(msg) || msg.chat.id != group.tg_chat_id
        || group.bot_id != bot.id || !group.is_active {
        return Err(AppError::Forbidden("无法确认匿名群管理员身份".into()));
    }
    execute_points_adjustment(state, bot, group, tg, msg, command, args, "Telegram 匿名管理员（群身份，无法识别个人）").await
}

pub fn is_anonymous_group_admin_message(msg: &Message) -> bool {
    msg.chat.chat_type == "supergroup"
        && msg.sender_chat.as_ref().is_some_and(|chat| chat.id == msg.chat.id && chat.chat_type == "supergroup")
        && !msg.is_automatic_forward && msg.via_bot.is_none()
        && msg.forward_origin.is_none() && msg.forward_from.is_none() && msg.forward_from_chat.is_none()
}

/// Read a replied-to member's points without changing that member's balance.
pub async fn handle_query_points(state: &AppState, bot: &BotRecord, group: &GroupRecord, tg: &TelegramClient, msg: &Message, sender: Option<&TgUser>, command: &str, args: &str) -> AppResult<bool> {
    if command != "/checkpoints" { return Ok(false); }
    if !args.is_empty() || group.bot_id != bot.id || msg.chat.id != group.tg_chat_id || !group.is_active { reply(tg,group,msg,"请回复本群用户消息并发送「查积分」。").await; return Ok(true); }
    let authorized = if msg.sender_chat.is_some() { is_anonymous_group_admin_message(msg) } else if let Some(user)=sender.filter(|u| !u.is_bot && u.id > 0) {
        tg.get_chat_member(group.tg_chat_id,user.id).await.is_ok_and(|role|role.user.id==user.id && matches!(role.status.as_str(),"creator"|"administrator"))
    } else { false };
    if !authorized { reply(tg,group,msg,"仅本群管理员可以查询其他成员积分。").await; return Ok(true); }
    let target=msg.reply_to_message.as_ref().filter(|reply|reply.chat.id==msg.chat.id && reply.sender_chat.is_none()).and_then(|reply|reply.from.as_ref()).filter(|user|!user.is_bot && user.id>0);
    let Some(target)=target else { reply(tg,group,msg,"请回复本群真实用户的消息后发送「查积分」。").await; return Ok(true); };
    match state.storage.get_member(&group.id,target.id).await? {
        Some(member) => reply(tg,group,msg,&format!("{} 的当前积分：{} 分。",target.display_name(),member.points)).await,
        None => reply(tg,group,msg,"该成员暂无本群积分档案。").await,
    }
    Ok(true)
}

async fn execute_points_adjustment(
    state: &AppState, bot: &BotRecord, group: &GroupRecord, tg: &TelegramClient,
    msg: &Message, command: &str, args: &str, actor: &str,
) -> AppResult<bool> {
    let adjustment = match parse_adjustment(msg, command, args) {
        Ok(adjustment) => adjustment,
        Err(reason) => {
            reply_adjustment(state,tg, group, msg, &format!("ℹ️ {reason}\n回复群友消息发送：加积分 50 或 扣积分 20。\n也支持 /addpoints 50、/removepoints 20；不回复时使用 /addpoints 用户ID 50。\n多机器人群请指定：/addpoints@机器人用户名 50。" )).await;
            return Ok(true);
        }
    };
    let target_name = match tg
        .get_chat_member(group.tg_chat_id, adjustment.target_id)
        .await
    {
        Ok(member)
            if member.user.id == adjustment.target_id
                && !member.user.is_bot
                && (matches!(
                    member.status.as_str(),
                    "creator" | "administrator" | "member"
                ) || (member.status == "restricted" && member.is_member == Some(true))) => {
                    let name=member.user.display_name();
                    if name == adjustment.target_id.to_string() { "该成员".to_string() } else { name }
                }
        Ok(_) => {
            reply_adjustment(
                state,tg,
                group,
                msg,
                "❌ 目标用户不在群内，或无法确认其当前成员状态。",
            )
            .await;
            return Ok(true);
        }
        Err(_) => {
            reply_adjustment(
                state,tg,
                group,
                msg,
                "❌ 无法验证目标用户的群成员身份，请检查用户 ID 和机器人权限。",
            )
            .await;
            return Ok(true);
        }
    };
    let event_key=if msg.message_id>0 { msg.message_id.to_string() } else if let Some(id)=msg.extra.get("__teleops_update_id").and_then(|v|v.as_i64()).filter(|id|*id>0) { format!("update:{}",id) } else {
        reply_adjustment(state,tg,group,msg,"❌ 无法确认该指令的唯一标识，请重试。").await;return Ok(true);
    };
    let ledger = PointsLedger {
        // Telegram message IDs are unique within a chat; namespace by bot and
        // internal group as well so retries cannot apply the same change twice.
        id: format!("group-adjust:{}:{}:{}", bot.id, group.id, event_key),
        group_id: group.id.clone(),
        tg_user_id: adjustment.target_id,
        delta: adjustment.delta,
        balance_after: 0,
        source: "admin_group_adjust".into(),
        remark: format!("{}；{}", actor, adjustment.reason),
        created_at: Utc::now().timestamp(),
    };
    match state.storage.atomic_adjust_points(&ledger).await {
        Ok(balance) => {
            reply_adjustment(
                state,tg,
                group,
                msg,
                &format!(
                    "✅ 已调整用户 {} 的积分：{:+}，该次操作后余额：{}。",
                    target_name, adjustment.delta, balance
                ),
            )
            .await;
        }
        Err(AppError::BadRequest(_)) => {
            reply_adjustment(state,tg, group, msg, "❌ 调整失败：余额不足或积分数值超出范围。").await;
        }
        Err(error) => {
            reply_adjustment(state,tg, group, msg, "❌ 积分调整暂时不可用，请稍后重试。").await;
            return Err(error);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addressed_commands_are_scoped_to_the_correct_bot() {
        for text in [
            "/ban@MyBot 42",
            "@MyBot /ban 42",
            "@mybot ban 42",
            "/BAN 42",
        ] {
            assert_eq!(
                parse_group_command(text, "MyBot"),
                ParsedGroupCommand::Command {
                    command: "/ban".into(),
                    args: "42".into()
                }
            );
        }
        assert_eq!(
            parse_group_command("/ban@OtherBot 42", "MyBot"),
            ParsedGroupCommand::OtherBot
        );
        assert_eq!(
            parse_group_command("@OtherBot /ban 42", "MyBot"),
            ParsedGroupCommand::OtherBot
        );
        assert_eq!(
            parse_group_command("@OtherBot ban 42", "MyBot"),
            ParsedGroupCommand::OtherBot
        );
        assert_eq!(
            parse_group_command("@OtherBot 加积分 50", "MyBot"),
            ParsedGroupCommand::OtherBot
        );
        assert_eq!(
            parse_group_command("@MyBot 加积分 50", "MyBot"),
            ParsedGroupCommand::Command {
                command: "/addpoints".into(),
                args: "50".into()
            }
        );
        assert_eq!(
            parse_group_command("@MyBot 封禁 42", "MyBot"),
            ParsedGroupCommand::Command {
                command: "/ban".into(),
                args: "42".into()
            }
        );
        assert_eq!(
            parse_group_command("@MyBot 增加积分 50", "MyBot"),
            ParsedGroupCommand::Command {
                command: "/addpoints".into(),
                args: "50".into()
            }
        );
        assert_eq!(
            parse_group_command("@MyBot 减少积分 20", "MyBot"),
            ParsedGroupCommand::Command {
                command: "/removepoints".into(),
                args: "20".into()
            }
        );
        assert_eq!(
            parse_group_command("@MyBot 管理", "MyBot"),
            ParsedGroupCommand::Command {
                command: "/admin".into(),
                args: "".into()
            }
        );
        assert_eq!(
            parse_group_command("@OtherBot 管理", "MyBot"),
            ParsedGroupCommand::OtherBot
        );
        assert_eq!(
            parse_group_command("管理", "MyBot"),
            ParsedGroupCommand::NotCommand
        );
        assert_eq!(
            parse_group_command("/加积分 50", "MyBot"),
            ParsedGroupCommand::Command { command: "/addpoints".into(), args: "50".into() }
        );
        assert_eq!(
            parse_group_command("@someone 你好", "MyBot"),
            ParsedGroupCommand::NotCommand
        );
        assert_eq!(
            parse_group_command("@admin 有人违规", "MyBot"),
            ParsedGroupCommand::NotCommand
        );
        assert_eq!(
            parse_group_command("/ban@MyBot 42", ""),
            ParsedGroupCommand::OtherBot
        );
        assert_eq!(
            parse_group_command("hello /ban", "MyBot"),
            ParsedGroupCommand::NotCommand
        );
        assert_eq!(
            parse_group_command("@MyBot", "MyBot"),
            ParsedGroupCommand::NotCommand
        );
    }

    fn message(reply: bool) -> Message {
        let target = serde_json::json!({"message_id": 1, "date": 1, "chat": {"id": -100, "type":"supergroup"}, "from": {"id": 42, "is_bot": false, "first_name": "member"}});
        serde_json::from_value(serde_json::json!({
            "message_id": 2, "date": 1, "chat": {"id": -100, "type": "supergroup"},
            "reply_to_message": if reply { Some(target) } else { None }
        }))
        .unwrap()
    }

    #[test]
    fn points_commands_use_explicit_or_replied_user_and_validate_amounts() {
        let reply = message(true);
        let adjustment = parse_adjustment(&reply, "/addpoints", "50 reward").unwrap();
        assert_eq!(
            (
                adjustment.target_id,
                adjustment.delta,
                adjustment.reason.as_str()
            ),
            (42, 50, "reward")
        );
        let adjustment = parse_adjustment(&message(false), "/removepoints", "123 20").unwrap();
        assert_eq!((adjustment.target_id, adjustment.delta), (123, -20));
        assert!(parse_adjustment(&reply, "/removepoints", "-3").is_err());
        assert!(parse_adjustment(&reply, "/addpoints", "0").is_err());
        assert!(parse_adjustment(&message(false), "/addpoints", "-100 2").is_err());
        let mut cross_group = message(true);
        cross_group.reply_to_message.as_mut().unwrap().chat.id = -200;
        assert!(parse_adjustment(&cross_group, "/addpoints", "10").is_err());
    }

    #[test]
    fn chinese_point_aliases_require_a_reply_and_respect_addressing() {
        for (alias, expected) in [("加分", "/addpoints"), ("加积分", "/addpoints"),
            ("增加积分", "/addpoints"), ("减分", "/removepoints"),
            ("扣分", "/removepoints"), ("扣积分", "/removepoints"), ("减少积分", "/removepoints")] {
            let mut msg = message(true);
            msg.text = Some(format!("{alias} 20 活动奖励"));
            assert_eq!(parse_group_message_command(&msg, "MyBot"), ParsedGroupCommand::Command {
                command: expected.into(), args: "20 活动奖励".into() });
            msg.reply_to_message = None;
            assert_eq!(parse_group_message_command(&msg, "MyBot"), ParsedGroupCommand::NotCommand);
            assert_eq!(parse_group_command(&format!("@OtherBot {alias} 20"), "MyBot"), ParsedGroupCommand::OtherBot);
            assert_eq!(parse_group_command(&format!("/{alias}@OtherBot 20"), "MyBot"), ParsedGroupCommand::OtherBot);
        }
        let mut msg = message(true);
        msg.text = Some("今天加积分 20".into());
        assert_eq!(parse_group_message_command(&msg, "MyBot"), ParsedGroupCommand::NotCommand);
    }
}
