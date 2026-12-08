//! Group-specific content rules. Violations are deleted after delivery; this
//! deliberately does not change Telegram's existing per-member restrictions.
use crate::{error::AppResult, models::{BotRecord, GroupMember, GroupRecord, LevelContentRule}, state::AppState, telegram::{Message, TelegramClient, User}};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { Text, Sticker, Photo, Video, Link, Document, Audio, Voice, Poll }

impl Kind {
    fn label(self) -> &'static str { match self { Self::Text => "文字", Self::Sticker => "表情或表情包", Self::Photo => "图片", Self::Video => "视频", Self::Link => "链接", Self::Document=>"文件",Self::Audio=>"音频",Self::Voice=>"语音",Self::Poll=>"投票" } }
    fn key(self) -> &'static str { match self { Self::Text => "text", Self::Sticker => "stickers", Self::Photo => "photos", Self::Video => "videos", Self::Link => "links",Self::Document=>"documents",Self::Audio=>"audio",Self::Voice=>"voice",Self::Poll=>"polls" } }
    fn allowed(self, rule: &LevelContentRule) -> bool { match self { Self::Text => rule.text, Self::Sticker => rule.stickers, Self::Photo => rule.photos, Self::Video => rule.videos, Self::Link => rule.links,Self::Document=>rule.documents,Self::Audio=>rule.audio,Self::Voice=>rule.voice,Self::Poll=>rule.polls } }
}

fn contains_emoji(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x1f000..=0x1faff | 0x2600..=0x27bf))
}

fn types(msg: &Message) -> Vec<Kind> {
    let mut result = Vec::new();
    let text = msg.text.as_deref().or(msg.caption.as_deref()).unwrap_or("");
    let caption_links = msg.extra.get("caption_entities").and_then(|v| v.as_array()).is_some_and(|items| items.iter().any(|e| matches!(e.get("type").and_then(|v|v.as_str()), Some("url" | "text_link"))));
    if crate::engine::moderation::contains_link(msg, text) || caption_links { result.push(Kind::Link); }
    let document_mime=msg.extra.get("document").and_then(|d|d.get("mime_type")).and_then(Value::as_str).unwrap_or("");
    if msg.extra.contains_key("photo") || document_mime.starts_with("image/") { result.push(Kind::Photo); }
    if msg.extra.contains_key("video") || msg.extra.contains_key("video_note") || document_mime.starts_with("video/") { result.push(Kind::Video); }
    if msg.extra.contains_key("document") { result.push(Kind::Document); }
    if msg.extra.contains_key("audio") { result.push(Kind::Audio); }
    if msg.extra.contains_key("voice") { result.push(Kind::Voice); }
    if msg.extra.contains_key("poll") { result.push(Kind::Poll); }
    if msg.extra.contains_key("sticker") || msg.extra.contains_key("animation") || msg.extra.contains_key("dice") || msg.extra.contains_key("game") || contains_emoji(text)
        || msg.entities.as_ref().is_some_and(|items| items.iter().any(|e| e.entity_type == "custom_emoji")) { result.push(Kind::Sticker); }
    if !text.is_empty() || ["contact","location","venue"].iter().any(|key|msg.extra.contains_key(*key)) { result.push(Kind::Text); }
    result
}

fn violation(group: &GroupRecord, points: i64, msg: &Message) -> Option<(Kind, String, String)> {
    let cfg = &group.settings.level_content_permissions;
    if !cfg.enabled || group.settings.validate_points_levels().is_err() || group.settings.validate_level_content_permissions().is_err() { return None; }
    let levels = &group.settings.points_levels;
    let index = levels.iter().rposition(|l| l.min_points <= points.max(0)).unwrap_or(0);
    let current = &levels[index];
    let rule = cfg.rules.iter().find(|r| r.min_points == current.min_points)?;
    let blocked = types(msg).into_iter().find(|kind| !kind.allowed(rule))?;
    let required = levels.iter().skip(index + 1).find(|level| cfg.rules.iter().find(|rule|rule.min_points==level.min_points).map_or(true, |rule| blocked.allowed(rule)));
    Some((blocked, current.label.clone(), required.map_or_else(|| "管理员开放相应权限".to_string(), |l| l.label.clone())))
}

pub async fn enforce(state: &AppState, group: &GroupRecord, tg: &TelegramClient, msg: &Message, sender: &User, member: &GroupMember) -> AppResult<bool> {
    let Some((kind, current, required)) = violation(group, member.points, msg) else { return Ok(false) };
    if state.storage.has_level_permission_whitelist(&group.id, sender.id).await? { return Ok(false); }
    // Administrators are exempt. Failure to identify their role must never
    // cause accidental deletion of an administrator's message.
    let role = tg.get_chat_member(group.tg_chat_id, sender.id).await?;
    if role.user.id != sender.id || role.user.is_bot || matches!(role.status.as_str(), "administrator" | "creator") { return Ok(false); }
    if !tg.delete_incoming(msg, sender.id).await? {
        return Err(crate::error::AppError::Telegram("未能删除不符合等级权限的消息".into()));
    }
    let cfg = &group.settings.level_content_permissions;
    let notice = cfg.notices.get(kind.key()).filter(|s| !s.is_empty()).unwrap_or(&cfg.notice)
        .replace("{user}", &sender.display_name()).replace("{level}", &current)
        .replace("{required_level}", &required).replace("{type}", kind.label());
    if !notice.trim().is_empty() {
        let _ = tg.send_message(group.tg_chat_id, &notice, None, None, None, msg.message_thread_id).await;
    }
    Ok(true)
}

fn command_matches(text: &str, command: &str, bot: &BotRecord) -> bool {
    let text = text.trim(); let command = command.trim();
    if command.is_empty() { return false; }
    if text.eq_ignore_ascii_case(command) { return true; }
    let username = bot.username.trim().trim_start_matches('@');
    if username.is_empty() { return false; }
    text.eq_ignore_ascii_case(&format!("@{username} {command}"))
        || (command.starts_with('/') && text.eq_ignore_ascii_case(&format!("{command}@{username}")))
}

/// Only a reply to a real user in this chat can modify this dedicated list.
pub async fn handle_whitelist(state: &AppState, bot: &BotRecord, group: &GroupRecord, tg: &TelegramClient, msg: &Message, sender: Option<&User>, anonymous: bool) -> AppResult<bool> {
    let cfg=&group.settings.level_content_permissions;
    if !cfg.enabled || group.bot_id != bot.id || msg.chat.id != group.tg_chat_id { return Ok(false); }
    let text=msg.text.as_deref().unwrap_or("");
    let enabled=if command_matches(text,&cfg.whitelist_add_command,bot) { true } else if command_matches(text,&cfg.whitelist_remove_command,bot) { false } else { return Ok(false) };
    let authorized = if anonymous { crate::engine::admin_group::is_anonymous_group_admin_message(msg) } else if let Some(sender)=sender.filter(|u|!u.is_bot && u.id>0) {
        tg.get_chat_member(group.tg_chat_id,sender.id).await.map(|role| role.user.id==sender.id && matches!(role.status.as_str(),"creator"|"administrator")).unwrap_or(false)
    } else { false };
    if !authorized { let _=tg.send_message(group.tg_chat_id,"仅群管理员可管理等级权限白名单。",None,None,Some(msg.message_id),msg.message_thread_id).await; return Ok(true); }
    let target=msg.reply_to_message.as_ref().filter(|reply| reply.chat.id==msg.chat.id && reply.sender_chat.is_none()).and_then(|reply|reply.from.as_ref()).filter(|user|!user.is_bot && user.id>0);
    let Some(target)=target else { let _=tg.send_message(group.tg_chat_id,"请回复本群真实成员的消息后发送此指令。",None,None,Some(msg.message_id),msg.message_thread_id).await; return Ok(true) };
    state.storage.set_level_permission_whitelist(&group.id,target.id,enabled,chrono::Utc::now().timestamp()).await?;
    let audit=crate::models::AuditLog{id:uuid::Uuid::new_v4().to_string(),user_id:None,
        username:if anonymous {"Telegram 匿名管理员".into()} else {sender.map_or_else(||"Telegram 管理员".into(),|u|u.display_name())},
        action:if enabled {"level_whitelist_add".into()} else {"level_whitelist_remove".into()},target_type:"group_member".into(),
        target_id:format!("{}:{}",group.id,target.id),detail:format!("operator_tg_id={}",sender.map_or(0,|u|u.id)),created_at:chrono::Utc::now().timestamp()};
    if let Err(error)=state.storage.add_audit_log(&audit).await {tracing::warn!(group_id=%group.id,error=%error,"Failed to record level whitelist audit");}
    let template=if enabled {&cfg.whitelist_added_notice} else {&cfg.whitelist_removed_notice};
    let mut notice=template.replace("{user}",&target.display_name());
    if anonymous && notice.trim().is_empty() {notice=format!("已将 {} {}等级权限白名单。",target.display_name(),if enabled {"加入"} else {"移出"});}
    if !notice.trim().is_empty() { crate::engine::admin_feedback::send_result(tg,group,msg,&notice).await; }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GroupSettings;
    use serde_json::json;

    fn message(value: serde_json::Value) -> Message {
        let mut base = json!({"message_id":1,"date":1,"chat":{"id":-100,"type":"supergroup"},"from":{"id":42,"first_name":"User"}});
        base.as_object_mut().unwrap().extend(value.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }
    fn group() -> GroupRecord {
        let mut settings = GroupSettings::default();
        settings.level_content_permissions.enabled = true;
        settings.level_content_permissions.rules = vec![LevelContentRule { min_points: 0, photos: false, videos: false, stickers: false, links: false, ..Default::default() }];
        GroupRecord {id:"g".into(),bot_id:"bot".into(),tg_chat_id:-100,title:"group".into(),chat_type:"supergroup".into(),is_forum:false,is_active:true,settings,created_at:0,updated_at:0}
    }
    #[test]
    fn content_rules_follow_balance_and_classify_media_and_links() {
        let g=group();
        for (value, kind) in [
            (json!({"photo":[{"file_id":"x"}]}),Kind::Photo),
            (json!({"document":{"file_id":"x","mime_type":"image/png"}}),Kind::Photo),
            (json!({"video":{"file_id":"x"}}),Kind::Video),
            (json!({"sticker":{"file_id":"x"}}),Kind::Sticker),
            (json!({"text":"😀"}),Kind::Sticker),
            (json!({"text":"site","entities":[{"type":"text_link","offset":0,"length":4,"url":"https://example.com"}]}),Kind::Link),
            (json!({"photo":[],"caption":"site","caption_entities":[{"type":"text_link","offset":0,"length":4}]}),Kind::Link),
        ] {
            let msg=message(value);
            assert_eq!(violation(&g,0,&msg).unwrap().0,kind);
            assert!(violation(&g,100,&msg).is_none());
        }
        assert!(violation(&g,0,&message(json!({"text":"你好"}))).is_none());
        let (_, current, required)=violation(&g,99,&message(json!({"photo":[]}))).unwrap();
        assert_eq!((current.as_str(),required.as_str()),("社群新人","青铜成员"));
    }
    #[test]
    fn disabled_or_invalid_rules_do_not_restrict_existing_groups() {
        let mut g=group(); let msg=message(json!({"photo":[]}));
        g.settings.level_content_permissions.enabled=false;
        assert!(violation(&g,0,&msg).is_none());
        g.settings.level_content_permissions.enabled=true;
        g.settings.level_content_permissions.rules.push(LevelContentRule::default());
        assert!(g.settings.validate_level_content_permissions().is_err());
        assert!(violation(&g,0,&msg).is_none());
    }
}
