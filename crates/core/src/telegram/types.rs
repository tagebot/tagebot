use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct TgResponse<T> {
    pub ok: bool,
    pub result: Option<T>,
    pub description: Option<String>,
}

/// Delivery status reported by Telegram's getWebhookInfo method.
#[derive(Debug, Clone, Deserialize)]
pub struct WebhookInfo {
    pub url: String,
    pub pending_update_count: i64,
    pub last_error_date: Option<i64>,
    pub last_error_message: Option<String>,
    pub allowed_updates: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
    pub edited_message: Option<Message>,
    pub callback_query: Option<CallbackQuery>,
    pub chat_member: Option<ChatMemberUpdated>,
    pub my_chat_member: Option<ChatMemberUpdated>,
    pub chat_join_request: Option<ChatJoinRequest>,
}

impl Update {
    /// These updates only reconcile stored group identity/membership and can be
    /// retried if storage is temporarily unavailable. Other handlers have not
    /// all acquired durable idempotency keys yet.
    pub fn is_group_lifecycle(&self) -> bool {
        self.my_chat_member.is_some()
            || self.message.as_ref().is_some_and(|message| {
                message.migrate_to_chat_id.is_some() || message.migrate_from_chat_id.is_some()
            })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatInviteLink {
    pub invite_link: String,
    pub name: Option<String>,
    #[serde(default)]
    pub creates_join_request: bool,
    #[serde(default)]
    pub is_revoked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatJoinRequest {
    pub chat: Chat,
    pub from: User,
    pub date: i64,
    pub bio: Option<String>,
    pub invite_link: Option<ChatInviteLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub first_name: String,
    pub last_name: Option<String>,
    pub username: Option<String>,
}

impl User {
    pub fn display_name(&self) -> String {
        let mut s = self.first_name.clone();
        if let Some(ln) = &self.last_name {
            if !ln.is_empty() {
                s.push(' ');
                s.push_str(ln);
            }
        }
        if s.trim().is_empty() {
            self.username
                .clone()
                .map(|u| format!("@{u}"))
                .unwrap_or_else(|| "未知用户".to_string())
        } else {
            s
        }
    }

    pub fn mention_html(&self) -> String {
        let escaped = escape_html(&self.display_name());
        format!("<a href=\"tg://user?id={}\">{}</a>", self.id, escaped)
    }
}

pub fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: i64,
    #[serde(rename = "type")]
    pub chat_type: String, // private | group | supergroup | channel
    pub title: Option<String>,
    pub username: Option<String>,
    #[serde(default)]
    pub is_forum: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatFullInfo {
    #[serde(flatten)]
    pub chat: Chat,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub permissions: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub message_id: i64,
    pub message_thread_id: Option<i64>,
    pub from: Option<User>,
    pub chat: Chat,
    pub date: i64,
    pub text: Option<String>,
    pub caption: Option<String>,
    pub reply_to_message: Option<Box<Message>>,
    pub new_chat_members: Option<Vec<User>>,
    pub left_chat_member: Option<User>,
    /// Telegram may deliver both halves of a group-to-supergroup migration.
    /// Chat IDs can exceed 32 bits; retain the full signed 64-bit value.
    pub migrate_to_chat_id: Option<i64>,
    pub migrate_from_chat_id: Option<i64>,
    pub forward_origin: Option<serde_json::Value>,
    pub forward_from: Option<User>,
    pub forward_from_chat: Option<Chat>,
    pub via_bot: Option<User>,
    pub sender_chat: Option<Chat>,
    #[serde(default)]
    pub is_automatic_forward: bool,
    pub entities: Option<Vec<MessageEntity>>,
    /// Media and caption metadata are retained for content-permission checks.
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageEntity {
    #[serde(rename = "type")]
    pub entity_type: String,
    pub offset: i64,
    pub length: i64,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallbackQuery {
    pub id: String,
    pub from: User,
    pub message: Option<Message>,
    pub data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMemberUpdated {
    pub chat: Chat,
    pub from: User,
    pub date: i64,
    pub old_chat_member: ChatMember,
    pub new_chat_member: ChatMember,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMember {
    pub status: String, // creator | administrator | member | restricted | left | kicked
    pub user: User,
    #[serde(default)]
    pub can_restrict_members: bool,
    #[serde(default)]
    pub can_delete_messages: bool,
    #[serde(default)]
    pub can_change_info: bool,
    #[serde(default)]
    pub can_manage_tags: bool,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub is_member: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InlineKeyboardButton {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_text: Option<CopyTextButton>,
}

/// Telegram Bot API 7.11+ clipboard action for inline keyboard buttons.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopyTextButton {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InlineKeyboardMarkup {
    pub inline_keyboard: Vec<Vec<InlineKeyboardButton>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotCommand {
    pub command: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BotCommandScope {
    Default,
    AllPrivateChats,
    AllGroupChats,
    AllChatAdministrators,
    Chat { chat_id: i64 },
    ChatAdministrators { chat_id: i64 },
}
