//! Private administrator feedback, including anonymous group administrators.
use std::{collections::HashMap, sync::{Mutex, OnceLock}};
use chrono::Utc;
use uuid::Uuid;
use crate::{error::AppResult, models::{BotRecord, GroupRecord}, state::AppState,
    telegram::{CallbackQuery, InlineKeyboardButton, InlineKeyboardMarkup, Message, TelegramClient}};

struct ResultEntry {
    source:String, bot_id:String, group_id:String, chat_id:i64, notice_message_id:i64,
    text:String, expires_at:i64,
}
static RESULTS:OnceLock<Mutex<HashMap<String,ResultEntry>>> = OnceLock::new();
const TTL_SECONDS:i64=600;
const MAX_RESULTS:usize=4096;

/// For real users, prefer Telegram's private group response and then a private
/// chat if delivery fails. Anonymous updates carry no personal user ID; use a
/// neutral group button and reveal the result only after a fresh admin check.
pub async fn send_result(tg:&TelegramClient,group:&GroupRecord,msg:&Message,text:&str) -> Option<Message> {
    if msg.sender_chat.is_some() {
        if !crate::engine::admin_group::is_anonymous_group_admin_message(msg) { return None; }
        return match tg.without_ephemeral_target().send_message(group.tg_chat_id,text,None,None,Some(msg.message_id),msg.message_thread_id).await {
            Ok(sent)=>Some(sent),
            Err(error)=>{tracing::warn!(group_id=%group.id,error=%error,"Anonymous administrator feedback failed");None}
        };
    }
    if msg.sender_chat.is_none() {
        match tg.send_message(group.tg_chat_id,text,None,None,Some(msg.message_id),msg.message_thread_id).await {
            Ok(sent) => return Some(sent),
            Err(error) => tracing::warn!(group_id=%group.id,error=%error,"Private administrator feedback failed"),
        }
        if let Some(user)=msg.from.as_ref().filter(|u|!u.is_bot && u.id>0) {
            match tg.send_message(user.id,text,None,None,None,None).await {
                Ok(sent) => return Some(sent),
                Err(error) => tracing::warn!(group_id=%group.id,error=%error,"Administrator direct-message fallback failed"),
            }
        }
    }

    let event=if msg.message_id>0 {format!("message:{}",msg.message_id)}
        else if let Some(id)=msg.extra.get("__teleops_update_id").and_then(|v|v.as_i64()).filter(|id|*id>0) {format!("update:{id}")}
        else {tracing::warn!(group_id=%group.id,"Cannot identify administrator feedback event");return None};
    let source=format!("{}:{}:{event}",group.bot_id,group.id);
    let now=Utc::now().timestamp();
    let token={
        let mut results=RESULTS.get_or_init(||Mutex::new(HashMap::new())).lock().unwrap_or_else(|e|e.into_inner());
        results.retain(|_,entry|entry.expires_at>now);
        if let Some(entry)=results.values_mut().find(|entry|entry.source==source) {
            entry.text=text.chars().take(200).collect(); entry.expires_at=now+TTL_SECONDS;
            return None;
        }
        if results.len()>=MAX_RESULTS {
            if let Some(oldest)=results.iter().min_by_key(|(_,entry)|entry.expires_at).map(|(id,_)|id.clone()) {results.remove(&oldest);}
        }
        let token=Uuid::new_v4().simple().to_string();
        results.insert(token.clone(),ResultEntry{source,bot_id:group.bot_id.clone(),group_id:group.id.clone(),chat_id:group.tg_chat_id,
            notice_message_id:0,text:text.chars().take(200).collect(),expires_at:now+TTL_SECONDS});
        token
    };
    let markup=InlineKeyboardMarkup{inline_keyboard:vec![vec![InlineKeyboardButton{text:"管理员查看结果".into(),callback_data:Some(format!("ares:{token}")),url:None,copy_text:None}]]};
    let public=tg.without_ephemeral_target();
    match public.send_message(group.tg_chat_id,"🔒 管理指令已收到，管理员可点击查看执行结果。",None,Some(markup),Some(msg.message_id),msg.message_thread_id).await {
        Ok(notice)=>{
            if let Some(results)=RESULTS.get() {
                if let Some(entry)=results.lock().unwrap_or_else(|e|e.into_inner()).get_mut(&token) {entry.notice_message_id=notice.message_id;}
            }
            Some(notice)
        },
        Err(error)=>{
            if let Some(results)=RESULTS.get() {results.lock().unwrap_or_else(|e|e.into_inner()).remove(&token);}
            tracing::warn!(group_id=%group.id,error=%error,"Administrator feedback button could not be delivered");
            None
        }
    }
}

pub async fn handle_callback(state:&AppState,bot:&BotRecord,tg:&TelegramClient,cb:&CallbackQuery,id:&str)->AppResult<()> {
    let Some(message)=cb.message.as_ref() else {let _=tg.answer_callback_query(&cb.id,Some("请在所属群组中查看结果。"),true).await;return Ok(())};
    if cb.from.is_bot || cb.from.id<=0 {let _=tg.answer_callback_query(&cb.id,Some("无法确认管理员身份。"),true).await;return Ok(())}
    let saved={
        let results=RESULTS.get_or_init(||Mutex::new(HashMap::new())).lock().unwrap_or_else(|e|e.into_inner());
        results.get(id).filter(|entry|entry.bot_id==bot.id && entry.chat_id==message.chat.id && entry.notice_message_id==message.message_id && entry.expires_at>Utc::now().timestamp())
            .map(|entry|(entry.group_id.clone(),entry.text.clone()))
    };
    let Some((group_id,text))=saved else {let _=tg.answer_callback_query(&cb.id,Some("结果已过期，请查看后台记录，避免重复操作。"),true).await;return Ok(())};
    let group=state.storage.get_group_by_chat(&bot.id,message.chat.id).await?;
    let authorized_group=group.is_some_and(|group|group.id==group_id && group.is_active && !group.settings.removed_from_management);
    let authorized=if authorized_group {tg.get_chat_member(message.chat.id,cb.from.id).await.is_ok_and(|member|
        member.user.id==cb.from.id && !member.user.is_bot && matches!(member.status.as_str(),"creator"|"administrator"))} else {false};
    let answer=if authorized {text.as_str()} else {"仅本群管理员可查看操作结果。"};
    let _=tg.answer_callback_query(&cb.id,Some(answer),true).await;
    Ok(())
}
