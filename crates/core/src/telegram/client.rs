use crate::error::{AppError, AppResult};
use crate::telegram::types::*;
use crate::traits::HttpClient;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::sync::Arc;

// Telegram's message HTML supports newlines, but not HTML <br> tags.
fn telegram_message_text(text: &str, parse_mode: Option<&str>) -> String {
    if parse_mode != Some("HTML") {
        return text.to_owned();
    }
    let mut result = String::with_capacity(text.len());
    let mut remaining = text;
    while let Some(start) = remaining.find('<') {
        result.push_str(&remaining[..start]);
        remaining = &remaining[start..];
        let mut quote = None;
        let mut end = None;
        for (idx, ch) in remaining.char_indices().skip(1) {
            match (quote, ch) {
                (Some(q), c) if q == c => quote = None,
                (None, '\'' | '"') => quote = Some(ch),
                (None, '>') => { end = Some(idx); break; },
                _ => {}
            }
        }
        let Some(end) = end else { break };
        let tag = &remaining[1..end];
        let name = tag.trim().trim_end_matches('/').trim_end();
        if name.eq_ignore_ascii_case("br") {
            result.push('\n');
        } else {
            result.push_str(&remaining[..=end]);
        }
        remaining = &remaining[end + 1..];
    }
    result.push_str(remaining);
    result
}

#[cfg(test)]
mod html_break_tests {
    use super::telegram_message_text;

    #[test]
    fn converts_html_breaks_without_changing_plain_or_escaped_text() {
        let input = "你好<br>world<BR />x<br/>&lt;br&gt;<a href=\"https://example.test/?q=<br>\">link</a>";
        assert_eq!(telegram_message_text(input, Some("HTML")), "你好\nworld\nx\n&lt;br&gt;<a href=\"https://example.test/?q=<br>\">link</a>");
        assert_eq!(telegram_message_text(input, None), input);
        assert_eq!(telegram_message_text(input, Some("MarkdownV2")), input);
    }
}

pub struct TelegramClient {
    http: Arc<dyn HttpClient>,
    token: String,
    api_base: String,
    ephemeral_target: Option<EphemeralTarget>,
}

#[derive(Clone)]
struct EphemeralTarget { chat_id:i64, user_id:i64, reply_id:Option<i64> }

impl TelegramClient {
    pub fn new(http: Arc<dyn HttpClient>, token: String) -> Self {
        Self {
            http,
            token,
            api_base: "https://api.telegram.org".to_string(),
            ephemeral_target: None,
        }
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, payload: Value) -> AppResult<T> {
        let url = format!("{}/bot{}/{}", self.api_base, self.token, method);
        let raw = self.http.post_json(&url, &payload).await?;
        let resp: TgResponse<T> = serde_json::from_value(raw)
            .map_err(|e| AppError::Telegram(format!("decode {method}: {e}")))?;
        if resp.ok {
            resp.result
                .ok_or_else(|| AppError::Telegram(format!("{method}: missing result")))
        } else {
            Err(AppError::Telegram(
                resp.description
                    .unwrap_or_else(|| format!("{method}: unknown telegram error")),
            ))
        }
    }

    pub async fn get_me(&self) -> AppResult<User> {
        self.call("getMe", json!({})).await
    }

    pub async fn get_chat_full(&self, chat_id: i64) -> AppResult<ChatFullInfo> {
        self.call("getChat", json!({"chat_id": chat_id})).await
    }

    pub async fn set_chat_permissions(&self, chat_id: i64, permissions: &Value) -> AppResult<bool> {
        self.call("setChatPermissions", json!({"chat_id":chat_id,"permissions":permissions,"use_independent_chat_permissions":true})).await
    }

    pub async fn set_chat_title(&self, chat_id: i64, title: &str) -> AppResult<bool> {
        self.call("setChatTitle", json!({"chat_id": chat_id, "title": title})).await
    }

    pub async fn set_chat_description(&self, chat_id: i64, description: &str) -> AppResult<bool> {
        self.call("setChatDescription", json!({"chat_id": chat_id, "description": description})).await
    }

    pub async fn set_chat_member_tag(&self, chat_id: i64, user_id: i64, tag: &str) -> AppResult<bool> {
        self.call("setChatMemberTag", json!({"chat_id":chat_id,"user_id":user_id,"tag":tag})).await
    }

    pub async fn set_webhook(&self, url: &str, secret_token: &str) -> AppResult<bool> {
        self.call(
            "setWebhook",
            json!({
                "url": url,
                "secret_token": secret_token,
                "allowed_updates": ["message", "edited_message", "callback_query", "chat_member", "my_chat_member", "chat_join_request"],
            }),
        )
        .await
    }

    pub async fn delete_webhook(&self) -> AppResult<bool> {
        self.call("deleteWebhook", json!({ "drop_pending_updates": false }))
            .await
    }

    pub async fn get_webhook_info(&self) -> AppResult<WebhookInfo> {
        self.call("getWebhookInfo", json!({})).await
    }

    pub async fn get_updates(&self, offset: i64, timeout: i64) -> AppResult<Vec<Update>> {
        self.call(
            "getUpdates",
            json!({
                "offset": offset,
                "timeout": timeout,
                "allowed_updates": ["message", "edited_message", "callback_query", "chat_member", "my_chat_member", "chat_join_request"],
            }),
        )
        .await
    }

    pub async fn set_my_commands(&self, commands: &[BotCommand]) -> AppResult<bool> {
        self.set_my_commands_scoped(&BotCommandScope::Default, commands).await
    }

    pub async fn set_my_commands_scoped(
        &self,
        scope: &BotCommandScope,
        commands: &[BotCommand],
    ) -> AppResult<bool> {
        let commands: Vec<Value> = commands
            .iter()
            .map(|command| json!({"command":command.command,"description":command.description,"is_ephemeral":true}))
            .collect();
        self.call("setMyCommands", json!({ "scope": scope, "commands": commands }))
            .await
    }

    pub async fn delete_my_commands_scoped(&self, scope: &BotCommandScope) -> AppResult<bool> {
        self.call("deleteMyCommands", json!({ "scope": scope })).await
    }

    /// Keep bot feedback visible only to a real user in the originating group.
    pub fn with_ephemeral_target(&self, chat_id:i64, user_id:i64)->Self {
        Self {http:self.http.clone(),token:self.token.clone(),api_base:self.api_base.clone(),ephemeral_target:Some(EphemeralTarget{chat_id,user_id,reply_id:None})}
    }

    /// Reply directly to an incoming ephemeral command when Telegram supplies
    /// its temporary identifier; this also works for non-administrator bots.
    pub fn with_ephemeral_message(&self, chat_id:i64, user_id:i64, message:&Message)->Self {
        let mut client=self.with_ephemeral_target(chat_id,user_id);
        client.ephemeral_target.as_mut().unwrap().reply_id=message.extra.get("ephemeral_message_id").and_then(Value::as_i64).filter(|id|*id>0);
        client
    }

    pub fn without_ephemeral_target(&self)->Self {
        Self {http:self.http.clone(),token:self.token.clone(),api_base:self.api_base.clone(),ephemeral_target:None}
    }

    pub async fn send_message(
        &self,
        chat_id: i64,
        text: &str,
        parse_mode: Option<&str>,
        reply_markup: Option<InlineKeyboardMarkup>,
        reply_to_message_id: Option<i64>,
        message_thread_id: Option<i64>,
    ) -> AppResult<Message> {
        let mut body = json!({
            "chat_id": chat_id,
            "text": telegram_message_text(text, parse_mode),
            "disable_web_page_preview": true,
        });
        if let Some(pm) = parse_mode {
            body["parse_mode"] = json!(pm);
        }
        if let Some(rm) = reply_markup {
            body["reply_markup"] = serde_json::to_value(rm).unwrap_or(Value::Null);
        }
        let ephemeral=self.ephemeral_target.as_ref().filter(|target|target.chat_id==chat_id);
        if let Some(target)=ephemeral {
            body["ephemeral_message_parameters"]=json!({"receiver_user_id":target.user_id});
            if let Some(id)=target.reply_id {body["reply_parameters"]=json!({"ephemeral_message_id":id});}
        }
        if let Some(rid) = reply_to_message_id.filter(|id|ephemeral.is_none() && *id>0) {
            body["reply_to_message_id"] = json!(rid);
        }
        if let Some(tid) = message_thread_id {
            body["message_thread_id"] = json!(tid);
        }
        self.call("sendMessage", body).await
    }

    pub async fn edit_message_text(
        &self,
        chat_id: i64,
        message_id: i64,
        text: &str,
        parse_mode: Option<&str>,
        reply_markup: Option<InlineKeyboardMarkup>,
    ) -> AppResult<Value> {
        let mut body = json!({
            "chat_id": chat_id,
            "message_id": message_id,
            "text": telegram_message_text(text, parse_mode),
            "disable_web_page_preview": true,
        });
        if let Some(pm) = parse_mode {
            body["parse_mode"] = json!(pm);
        }
        if let Some(rm) = reply_markup {
            body["reply_markup"] = serde_json::to_value(rm).unwrap_or(Value::Null);
        }
        self.call("editMessageText", body).await
    }

    pub async fn edit_response(&self, message:&Message, text:&str, parse_mode:Option<&str>, reply_markup:Option<InlineKeyboardMarkup>)->AppResult<Value> {
        if let (Some(id),Some(user))=(message.extra.get("ephemeral_message_id").and_then(Value::as_i64),message.extra.get("receiver_user").and_then(|v|v.get("id")).and_then(Value::as_i64)) {
            let mut body=json!({"chat_id":message.chat.id,"receiver_user_id":user,"ephemeral_message_id":id,"text":telegram_message_text(text,parse_mode)});
            if let Some(mode)=parse_mode {body["parse_mode"]=json!(mode)}
            if let Some(markup)=reply_markup {body["reply_markup"]=serde_json::to_value(markup).unwrap_or(Value::Null)}
            return self.call("editEphemeralMessageText",body).await;
        }
        self.edit_message_text(message.chat.id,message.message_id,text,parse_mode,reply_markup).await
    }

    pub async fn delete_message(&self, chat_id: i64, message_id: i64) -> AppResult<bool> {
        self.call(
            "deleteMessage",
            json!({
                "chat_id": chat_id,
                "message_id": message_id,
            }),
        )
        .await
    }

    pub async fn delete_incoming(&self, message:&Message, sender_id:i64)->AppResult<bool> {
        if message.message_id>0 {return self.delete_message(message.chat.id,message.message_id).await;}
        let id=message.extra.get("ephemeral_message_id").and_then(Value::as_i64).filter(|id|*id>0).ok_or_else(||AppError::BadRequest("无法识别临时消息".into()))?;
        self.call("deleteEphemeralMessage",json!({"chat_id":message.chat.id,"receiver_user_id":sender_id,"ephemeral_message_id":id})).await
    }

    pub async fn pin_chat_message(
        &self,
        chat_id: i64,
        message_id: i64,
        disable_notification: bool,
    ) -> AppResult<bool> {
        self.call(
            "pinChatMessage",
            json!({
                "chat_id": chat_id,
                "message_id": message_id,
                "disable_notification": disable_notification,
            }),
        )
        .await
    }

    pub async fn answer_callback_query(
        &self,
        callback_query_id: &str,
        text: Option<&str>,
        show_alert: bool,
    ) -> AppResult<bool> {
        let mut body = json!({
            "callback_query_id": callback_query_id,
            "show_alert": show_alert,
        });
        if let Some(t) = text {
            body["text"] = json!(t);
        }
        self.call("answerCallbackQuery", body).await
    }

    pub async fn restrict_chat_member(
        &self,
        chat_id: i64,
        user_id: i64,
        can_send: bool,
        until_date: Option<i64>,
    ) -> AppResult<bool> {
        let mut body = json!({
            "chat_id": chat_id,
            "user_id": user_id,
            "permissions": {
                "can_send_messages": can_send,
                "can_send_audios": can_send,
                "can_send_documents": can_send,
                "can_send_photos": can_send,
                "can_send_videos": can_send,
                "can_send_video_notes": can_send,
                "can_send_voice_notes": can_send,
                "can_send_polls": can_send,
                "can_send_other_messages": can_send,
                "can_add_web_page_previews": can_send,
            }
        });
        if let Some(u) = until_date {
            body["until_date"] = json!(u);
        }
        self.call("restrictChatMember", body).await
    }

    pub async fn ban_chat_member(
        &self,
        chat_id: i64,
        user_id: i64,
        until_date: Option<i64>,
    ) -> AppResult<bool> {
        let mut body = json!({
            "chat_id": chat_id,
            "user_id": user_id,
        });
        if let Some(u) = until_date {
            body["until_date"] = json!(u);
        }
        self.call("banChatMember", body).await
    }

    pub async fn unban_chat_member(
        &self,
        chat_id: i64,
        user_id: i64,
        only_if_banned: bool,
    ) -> AppResult<bool> {
        self.call(
            "unbanChatMember",
            json!({
                "chat_id": chat_id,
                "user_id": user_id,
                "only_if_banned": only_if_banned,
            }),
        )
        .await
    }

    pub async fn get_chat_member(&self, chat_id: i64, user_id: i64) -> AppResult<ChatMember> {
        self.call(
            "getChatMember",
            json!({
                "chat_id": chat_id,
                "user_id": user_id,
            }),
        )
        .await
    }

    pub async fn get_chat_administrators(&self, chat_id: i64) -> AppResult<Vec<ChatMember>> {
        self.call("getChatAdministrators", json!({ "chat_id": chat_id }))
            .await
    }

    /// `getChat` returns ChatFullInfo; serde ignores its additional fields.
    pub async fn get_chat(&self, chat_id: i64) -> AppResult<Chat> {
        self.call("getChat", json!({ "chat_id": chat_id })).await
    }

    pub async fn create_chat_invite_link(
        &self,
        chat_id: i64,
        name: Option<&str>,
        creates_join_request: bool,
    ) -> AppResult<ChatInviteLink> {
        let mut body = json!({
            "chat_id": chat_id,
            "creates_join_request": creates_join_request,
        });
        if let Some(n) = name {
            body["name"] = json!(n);
        }
        self.call("createChatInviteLink", body).await
    }

    pub async fn approve_chat_join_request(&self, chat_id: i64, user_id: i64) -> AppResult<bool> {
        self.call(
            "approveChatJoinRequest",
            json!({ "chat_id": chat_id, "user_id": user_id }),
        )
        .await
    }

    pub async fn decline_chat_join_request(&self, chat_id: i64, user_id: i64) -> AppResult<bool> {
        self.call(
            "declineChatJoinRequest",
            json!({ "chat_id": chat_id, "user_id": user_id }),
        )
        .await
    }
}
