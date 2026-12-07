//! Group-scoped, explicitly addressed AI replies. No conversation history is sent.
use crate::{error::AppResult, models::{BotRecord, GroupRecord}, state::AppState, telegram::{Message, User}};
use chrono::Utc;
use serde_json::json;
use std::{collections::HashMap, sync::{Mutex, OnceLock}};

static LAST_REQUEST:OnceLock<Mutex<HashMap<(String,i64),i64>>> = OnceLock::new();

pub async fn complete(state:&AppState,cfg:&crate::models::AiReplyConfig,question:&str)->AppResult<String> {
    let key=crate::crypto::decrypt_aes_gcm(&state.app_secret,&cfg.api_key_encrypted)?;
    let body=json!({"model":cfg.model,"messages":[{"role":"system","content":cfg.system_prompt},{"role":"user","content":question}],"max_tokens":512});
    let value=state.http.post_ai_json(&cfg.endpoint,&key,&body).await?;
    let answer=value.pointer("/choices/0/message/content").and_then(|v|v.as_str()).map(str::trim).filter(|s|!s.is_empty())
        .ok_or_else(||crate::error::AppError::Telegram("AI 接口没有返回文本".into()))?;
    Ok(answer.chars().take(3000).collect())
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
    if msg.reply_to_message.as_ref().and_then(|m|m.from.as_ref()).is_some_and(|u|u.is_bot && u.id==bot.tg_bot_id) {
        return Some(text);
    }
    None
}

pub async fn handle(state:&AppState,bot:&BotRecord,group:&GroupRecord,msg:&Message,sender:&User)->AppResult<bool> {
    let cfg=&group.settings.ai_reply;
    if !cfg.enabled {return Ok(false);}
    let Some(question)=question(bot,msg) else {return Ok(false)};
    let tg=state.tg_client(bot)?;
    if question.chars().count()>2000 {
        let _=tg.send_message(group.tg_chat_id,"AI 提问请控制在 2000 字以内。",None,None,Some(msg.message_id),msg.message_thread_id).await;
        return Ok(true);
    }
    let now=Utc::now().timestamp();
    let allowed={
        let mut last=LAST_REQUEST.get_or_init(||Mutex::new(HashMap::new())).lock().unwrap_or_else(|e|e.into_inner());
        if last.len()>10_000 {last.retain(|_,time|now.saturating_sub(*time)<3600);}
        let key=(group.id.clone(),sender.id);
        if last.get(&key).is_some_and(|time|now.saturating_sub(*time)<cfg.cooldown_seconds as i64) {false}
        else {last.insert(key,now);true}
    };
    if !allowed {return Ok(true);}
    let result=complete(state,cfg,question).await;
    match result {
        Ok(answer)=>{let _=tg.send_message(group.tg_chat_id,&answer,None,None,Some(msg.message_id),msg.message_thread_id).await;},
        Err(error)=>{tracing::warn!(group_id=%group.id,error=%error,"AI reply failed");let _=tg.send_message(group.tg_chat_id,"AI 服务暂时不可用，请稍后重试或联系管理员。",None,None,Some(msg.message_id),msg.message_thread_id).await;}
    }
    Ok(true)
}
