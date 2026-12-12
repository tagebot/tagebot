//! Telegram private-chat administration. Every request rechecks current group
//! membership; callback data is treated as untrusted input.

use crate::error::AppResult;
use crate::models::{AuditLog, BotRecord, GroupRecord};
use crate::state::AppState;
use crate::telegram::{
    escape_html, CallbackQuery, ChatMember, InlineKeyboardButton, InlineKeyboardMarkup, Message,
    TelegramClient, User,
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use uuid::Uuid;

const PAGE_SIZE: i64 = 8;
const MAX_PAGE: i64 = 100_000;

#[derive(Debug, PartialEq, Eq)]
enum Action<'a> {
    Page(i64),
    Group(&'a str),
    Set {
        group_id: &'a str,
        key: &'static str,
        enabled: bool,
    },
}

fn valid_group_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

fn setting_key(short: &str) -> Option<&'static str> {
    match short {
        "v" => Some("verify_enabled"),
        "l" => Some("block_links"),
        "f" => Some("block_forwards"),
        "c" => Some("checkin_enabled"),
        _ => None,
    }
}

fn parse_action(data: &str) -> Option<Action<'_>> {
    let parts: Vec<_> = data.split(':').collect();
    match parts.as_slice() {
        ["adm", "p", page] => page
            .parse::<i64>()
            .ok()
            .filter(|p| (0..=MAX_PAGE).contains(p))
            .map(Action::Page),
        ["adm", "g", id] if valid_group_id(id) => Some(Action::Group(id)),
        ["adm", "s", short, value, id] if valid_group_id(id) => {
            let enabled = match *value {
                "1" => true,
                "0" => false,
                _ => return None,
            };
            Some(Action::Set {
                group_id: id,
                key: setting_key(short)?,
                enabled,
            })
        }
        _ => None,
    }
}

fn is_admin(member: &ChatMember) -> bool {
    matches!(member.status.as_str(), "creator" | "administrator")
}

fn is_actor_admin(member: &ChatMember, user_id: i64) -> bool {
    member.user.id == user_id && !member.user.is_bot && is_admin(member)
}

fn can_configure(member: &ChatMember) -> bool {
    member.status == "creator" || (member.status == "administrator" && member.can_change_info)
}

fn button(text: String, data: String) -> InlineKeyboardButton {
    InlineKeyboardButton {
        text,
        callback_data: Some(data),
        url: None,
        copy_text: None,
    }
}

fn url_button(text: String, url: String) -> InlineKeyboardButton {
    InlineKeyboardButton { text, callback_data: None, url: Some(url), copy_text: None }
}

async fn issue_web_login_ticket(state: &AppState, bot_id: &str, group_id: &str, telegram_id: i64, ttl_minutes: i64) -> AppResult<String> {
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let token_hash = hex::encode(Sha256::digest(token.as_bytes()));
    let now = Utc::now().timestamp();
    state.storage.create_telegram_login_ticket(&crate::models::TelegramLoginTicket {
        token_hash,
        bot_id: bot_id.to_string(),
        group_id: group_id.to_string(),
        telegram_id,
        expires_at: now.saturating_add(ttl_minutes.clamp(5, 24 * 60).saturating_mul(60)),
        consumed_at: None,
    }).await?;
    Ok(token)
}

async fn show_page(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    user: &User,
    page: i64,
    message: Option<&Message>,
) -> AppResult<()> {
    if !(0..=MAX_PAGE).contains(&page) {
        return Ok(());
    }
    // Limit Telegram membership checks to PAGE_SIZE even for large bot fleets.
    let groups = state
        .storage
        .list_bot_groups_page(&bot.id, page * PAGE_SIZE, PAGE_SIZE + 1)
        .await?;
    let settings = state.storage.get_system_settings().await?;
    let public_base = if settings.default_public_url.trim().is_empty() {
        state.public_url.trim()
    } else {
        settings.default_public_url.trim()
    };
    let login_base = if settings.telegram_login_enabled && public_base.starts_with("https://") {
        Some(public_base.trim_end_matches('/'))
    } else {
        None
    };
    let mut rows = Vec::new();
    for group in groups.iter().take(PAGE_SIZE as usize) {
        if group.bot_id != bot.id || !group.is_active || group.settings.removed_from_management || !valid_group_id(&group.id) {
            continue;
        }
        if let Ok(member) = tg.get_chat_member(group.tg_chat_id, user.id).await {
            if is_actor_admin(&member, user.id) {
                let title = if group.title.trim().is_empty() {
                    group.tg_chat_id.to_string()
                } else {
                    group.title.chars().take(48).collect()
                };
                let mut row = vec![button(title, format!("adm:g:{}", group.id))];
                if let Some(base) = login_base {
                    match issue_web_login_ticket(state, &bot.id, &group.id, user.id, settings.login_security.telegram_link_ttl_minutes).await {
                        Ok(ticket) => row.push(url_button("🌐 网页管理（免重复登录）".into(), format!("{base}/login?group_id={}&ticket={ticket}", group.id))),
                        Err(error) => tracing::warn!(group_id = %group.id, error = %error, "Unable to issue private admin login link"),
                    }
                }
                rows.push(row);
            }
        }
    }
    let mut nav = Vec::new();
    if page > 0 {
        nav.push(button("⬅️ 上一页".into(), format!("adm:p:{}", page - 1)));
    }
    if groups.len() > PAGE_SIZE as usize && page < MAX_PAGE {
        nav.push(button("下一页 ➡️".into(), format!("adm:p:{}", page + 1)));
    }
    if !nav.is_empty() {
        rows.push(nav);
    }
    let text = "🛠 <b>群管理</b>\n\n请选择要管理的群；列表仅显示您当前担任管理员的群。网页管理链接可直接登录，有效期按后台配置（默认 120 分钟），每个链接仅可使用一次。若本页没有可管理的群，可翻页继续查找。";
    let kb = if rows.is_empty() && message.is_none() {
        None
    } else {
        Some(InlineKeyboardMarkup {
            inline_keyboard: rows,
        })
    };
    if let Some(msg) = message {
        edit_or_send(tg, user.id, msg.message_id, text, kb).await?;
    } else {
        tg.send_message(user.id, text, Some("HTML"), kb, None, None)
            .await?;
    }
    Ok(())
}

async fn edit_or_send(
    tg: &TelegramClient,
    user_id: i64,
    message_id: i64,
    text: &str,
    keyboard: Option<InlineKeyboardMarkup>,
) -> AppResult<()> {
    if let Err(error) = tg
        .edit_message_text(user_id, message_id, text, Some("HTML"), keyboard.clone())
        .await
    {
        if !error
            .to_string()
            .to_ascii_lowercase()
            .contains("message is not modified")
        {
            tg.send_message(user_id, text, Some("HTML"), keyboard, None, None)
                .await?;
        }
    }
    Ok(())
}

/// Entry point for `/admin` and `/manage` in a private chat.
pub async fn show_admin_groups(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    user: &User,
) -> AppResult<()> {
    show_page(state, bot, tg, user, 0, None).await
}

async fn load_authorized_group(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    user: &User,
    group_id: &str,
) -> AppResult<Option<(GroupRecord, ChatMember)>> {
    let Some(group) = state.storage.get_group(group_id).await? else {
        return Ok(None);
    };
    if group.bot_id != bot.id || !group.is_active || group.settings.removed_from_management {
        return Ok(None);
    }
    let Ok(member) = tg.get_chat_member(group.tg_chat_id, user.id).await else {
        return Ok(None);
    };
    if !is_actor_admin(&member, user.id) {
        return Ok(None);
    }
    Ok(Some((group, member)))
}

fn render_group(group: &GroupRecord, member: &ChatMember) -> (String, InlineKeyboardMarkup) {
    let status = |b| if b { "开启" } else { "关闭" };
    let name = if group.title.trim().is_empty() {
        group.tg_chat_id.to_string()
    } else {
        group.title.clone()
    };
    let text = format!(
        "🛠 <b>{}</b>\n\n入群验证：{}\n禁止外链：{}\n禁止转发：{}\n群签到：{}\n\n{}",
        escape_html(&name),
        status(group.settings.verify_enabled),
        status(group.settings.block_links),
        status(group.settings.block_forwards),
        status(group.settings.checkin_enabled),
        if can_configure(member) {
            "点击下方按钮修改设置。"
        } else {
            "您可以查看配置；修改需要群主或拥有更改群资料权限的管理员。"
        }
    );
    let mut rows = Vec::new();
    if can_configure(member) {
        for (short, title, current) in [
            ("v", "入群验证", group.settings.verify_enabled),
            ("l", "禁止外链", group.settings.block_links),
            ("f", "禁止转发", group.settings.block_forwards),
            ("c", "群签到", group.settings.checkin_enabled),
        ] {
            let next = !current;
            rows.push(vec![button(
                format!("{}{}", if next { "开启" } else { "关闭" }, title),
                format!("adm:s:{short}:{}:{}", if next { 1 } else { 0 }, group.id),
            )]);
        }
    }
    rows.push(vec![button("⬅️ 返回群列表".into(), "adm:p:0".into())]);
    (
        text,
        InlineKeyboardMarkup {
            inline_keyboard: rows,
        },
    )
}

/// Handle only `adm:` callbacks whose originating message is in the actor's
/// private chat. Re-fetch and re-authorize before every read or write.
pub async fn handle_admin_callback(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    cb: &CallbackQuery,
) -> AppResult<()> {
    let Some(msg) = cb
        .message
        .as_ref()
        .filter(|m| !cb.from.is_bot && m.chat.chat_type == "private" && m.chat.id == cb.from.id)
    else {
        let _ = tg
            .answer_callback_query(&cb.id, Some("请在与机器人的私聊中操作。"), true)
            .await;
        return Ok(());
    };
    let Some(action) = cb.data.as_deref().and_then(parse_action) else {
        let _ = tg
            .answer_callback_query(&cb.id, Some("操作无效，请重新打开管理菜单。"), true)
            .await;
        return Ok(());
    };
    if let Action::Page(page) = action {
        let _ = tg.answer_callback_query(&cb.id, None, false).await;
        return show_page(state, bot, tg, &cb.from, page, Some(msg)).await;
    }
    let group_id = match &action {
        Action::Group(id) => *id,
        Action::Set { group_id, .. } => *group_id,
        Action::Page(_) => unreachable!(),
    };
    let Some((mut group, member)) =
        load_authorized_group(state, bot, tg, &cb.from, group_id).await?
    else {
        let _ = tg
            .answer_callback_query(&cb.id, Some("群组不可用或无法验证管理权限，请检查机器人及您的群权限。"), true)
            .await;
        return Ok(());
    };
    if let Action::Set { key, enabled, .. } = action {
        if !can_configure(&member) {
            let _ = tg
                .answer_callback_query(&cb.id, Some("需要群主或拥有更改群资料权限的管理员。"), true)
                .await;
            return Ok(());
        }
        if !state
            .storage
            .set_group_bool_setting(&bot.id, &group.id, key, enabled)
            .await?
        {
            let _ = tg
                .answer_callback_query(&cb.id, Some("群组不存在或已停止管理。"), true)
                .await;
            return Ok(());
        }
        let audit = AuditLog {
            id: Uuid::new_v4().to_string(),
            user_id: None,
            username: cb.from.display_name(),
            action: "group.settings.telegram".into(),
            target_type: "group".into(),
            target_id: group.id.clone(),
            detail: format!("Telegram user {} set {} to {}", cb.from.id, key, enabled),
            created_at: Utc::now().timestamp(),
        };
        if let Err(error) = state.storage.add_audit_log(&audit).await {
            tracing::warn!(error = %error, group_id = %group.id, "Unable to save Telegram admin audit log");
        }
        let _ = tg
            .answer_callback_query(&cb.id, Some("设置已更新"), false)
            .await;
        if let Some(current) = state.storage.get_group(&group.id).await? {
            group = current;
        }
    } else {
        let _ = tg.answer_callback_query(&cb.id, None, false).await;
    }
    let (text, markup) = render_group(&group, &member);
    edit_or_send(tg, cb.from.id, msg.message_id, &text, Some(markup)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn member(status: &str, can_change: bool) -> ChatMember {
        serde_json::from_value(json!({"status": status, "user": {"id": 42, "first_name": "test"}, "can_change_info": can_change})).unwrap()
    }

    #[test]
    fn callbacks_are_bounded_and_setting_keys_are_allowlisted() {
        let id = "12345678-1234-1234-1234-123456789abc";
        let action = format!("adm:s:v:0:{id}");
        assert!(action.len() <= 64);
        assert_eq!(
            parse_action(&action),
            Some(Action::Set {
                group_id: id,
                key: "verify_enabled",
                enabled: false
            })
        );
        assert!(parse_action(&format!("adm:s:other:1:{id}")).is_none());
        assert!(parse_action(&format!("adm:s:v:2:{id}")).is_none());
        assert!(parse_action("adm:p:-1").is_none());
        assert!(parse_action("adm:p:100001").is_none());
        assert!(parse_action("adm:g:../group").is_none());
    }

    #[test]
    fn only_current_admins_with_change_permission_may_configure() {
        assert!(can_configure(&member("creator", false)));
        assert!(can_configure(&member("administrator", true)));
        assert!(!can_configure(&member("administrator", false)));
        assert!(!can_configure(&member("member", true)));
        assert!(!is_admin(&member("left", true)));
        assert!(!is_actor_admin(&member("creator", false), 99));
        assert!(is_actor_admin(&member("creator", false), 42));
    }
}
