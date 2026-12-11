//! Group-scoped, explicitly addressed AI replies. No conversation history is sent.
use crate::{error::{AppError,AppResult}, models::{BotRecord, GroupRecord}, state::AppState, telegram::{Message, TelegramClient, User}};
use chrono::Utc;
use serde_json::json;
use std::{collections::HashMap, sync::{Mutex, OnceLock}};

struct RateState { request_at:i64, notice_at:Option<i64> }
static LAST_REQUEST:OnceLock<Mutex<HashMap<(String,i64),RateState>>> = OnceLock::new();

pub async fn complete(state:&AppState,cfg:&crate::models::AiReplyConfig,question:&str)->AppResult<String> {
    let key=crate::crypto::decrypt_aes_gcm(&state.app_secret,&cfg.api_key_encrypted)?;
    let body=json!({"model":cfg.model,"messages":[{"role":"system","content":cfg.system_prompt},{"role":"user","content":question}],"max_tokens":512});
    let value=state.http.post_ai_json(&cfg.endpoint,&key,&body).await?;
    let answer=value.pointer("/choices/0/message/content").and_then(|v|v.as_str()).map(str::trim).filter(|s|!s.is_empty())
        .ok_or_else(||crate::error::AppError::Telegram("AI 接口没有返回文本".into()))?;
    Ok(answer.chars().take(3000).collect())
}

async fn deliver(tg:&TelegramClient,group:&GroupRecord,msg:&Message,text:&str)->AppResult<()> {
    match tg.send_message(group.tg_chat_id,text,None,None,Some(msg.message_id),msg.message_thread_id).await {
        Ok(_)=>Ok(()),
        Err(AppError::Telegram(error)) if {
            let message=error.to_ascii_lowercase();
            message.contains("message to be replied not found") || message.contains("message to reply not found")
        } => {
            // The user's question may have been removed while the model was
            // processing it; a confirmed Telegram rejection is safe to retry.
            tg.send_message(group.tg_chat_id,text,None,None,None,msg.message_thread_id).await.map(|_|())
        }
        Err(error)=>Err(error),
    }
}

fn question<'a>(bot:&BotRecord,msg:&'a Message)->Option<&'a str> {
    let text=msg.text.as_deref()?.trim();
    if text.starts_with('/') {return None;}
    let username=bot.username.trim_start_matches('@');
    if !username.is_empty() {
        if let Some((mention,rest))=text.split_once(char::is_whitespace) {
            if mention.strip_prefix('@').is_some_and(|name|name.eq_ignore_ascii_case(username)) {
                let rest=rest.trim();
                if rest.is_empty() || rest.starts_with('/') {return None;}
                // Registered command aliases and admin operations remain owned by
                // the command dispatcher, not the AI provider.
                if let crate::engine::admin_group::ParsedGroupCommand::Command{command,..}=crate::engine::admin_group::parse_group_message_command(msg,username) {
                    if crate::engine::default_bot_commands().iter().any(|item|format!("/{}",item.command)==command)
                        || matches!(command.as_str(),"/checkpoints") {return None;}
                }
                return Some(rest);
            }
            // A reply that explicitly addresses another bot belongs to that bot.
            if mention.starts_with('@') {return None;}
        }
    }
    if msg.reply_to_message.as_ref().and_then(|m|m.from.as_ref()).is_some_and(|u|u.is_bot &&
        ((bot.tg_bot_id>0 && u.id==bot.tg_bot_id) || (bot.tg_bot_id==0 && !username.is_empty() && u.username.as_deref().is_some_and(|name|name.eq_ignore_ascii_case(username))))) {
        return Some(text);
    }
    None
}

pub async fn handle(state:&AppState,bot:&BotRecord,group:&GroupRecord,msg:&Message,sender:Option<&User>)->AppResult<bool> {
    let cfg=&group.settings.ai_reply;
    if !cfg.enabled {return Ok(false);}
    let sender_id=if msg.sender_chat.is_some() {
        if !crate::engine::admin_group::is_anonymous_group_admin_message(msg) {return Ok(false);}
        0 // Telegram exposes the group identity, not the anonymous admin's ID.
    } else if let Some(user)=sender.filter(|user|!user.is_bot && user.id>0) {user.id} else {return Ok(false)};
    let Some(question)=question(bot,msg) else {return Ok(false)};
    let tg=state.tg_client(bot)?;
    if question.chars().count()>2000 {
        if let Err(error)=deliver(&tg,group,msg,"AI 提问请控制在 2000 字以内。").await {tracing::warn!(group_id=%group.id,error=%error,"AI input notice delivery failed");}
        return Ok(true);
    }
    let now=Utc::now().timestamp();
    let (allowed,notice_delay)={
        let mut last=LAST_REQUEST.get_or_init(||Mutex::new(HashMap::new())).lock().unwrap_or_else(|e|e.into_inner());
        if last.len()>10_000 {last.retain(|_,entry|now.saturating_sub(entry.request_at)<3600);}
        let key=(group.id.clone(),sender_id);
        if let Some(entry)=last.get_mut(&key).filter(|entry|now.saturating_sub(entry.request_at)<cfg.cooldown_seconds as i64) {
            let notify=entry.notice_at.is_none_or(|time|now.saturating_sub(time)>=cfg.cooldown_seconds as i64);
            if notify {entry.notice_at=Some(now);}
            (false,notify.then_some((cfg.cooldown_seconds as i64-now.saturating_sub(entry.request_at)).max(1)))
        } else {last.insert(key,RateState{request_at:now,notice_at:None});(true,None)}
    };
    if !allowed {
        if let Some(seconds)=notice_delay {
            if let Err(error)=deliver(&tg,group,msg,&format!("AI 回复有冷却时间，请 {seconds} 秒后再试。")).await {
                tracing::warn!(group_id=%group.id,error=%error,"AI cooldown notice delivery failed");
            }
        }
        return Ok(true);
    }
    let result=complete(state,cfg,question).await;
    match result {
        Ok(answer)=>{if let Err(error)=deliver(&tg,group,msg,&answer).await {tracing::warn!(group_id=%group.id,error=%error,"AI response delivery failed");}},
        Err(error)=>{tracing::warn!(group_id=%group.id,error=%error,"AI reply failed");if let Err(error)=deliver(&tg,group,msg,"AI 服务暂时不可用，请稍后重试或联系管理员。").await {tracing::warn!(group_id=%group.id,error=%error,"AI error notice delivery failed");}}
    }
    Ok(true)
}
