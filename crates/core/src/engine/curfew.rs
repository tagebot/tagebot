//! Group-wide permission snapshots and scheduled curfew reconciliation.
use chrono::{Datelike, Timelike, Utc};
use serde_json::{json, Value};
use uuid::Uuid;
use crate::{error::{AppError, AppResult}, models::{BotRecord, CurfewConfig, GroupRecord}, state::AppState, telegram::{Message, TelegramClient, User}};

const SEND: &[&str] = &["can_send_messages","can_send_audios","can_send_documents","can_send_photos","can_send_videos","can_send_video_notes","can_send_voice_notes","can_send_polls","can_send_other_messages","can_add_web_page_previews"];

pub fn scheduled(cfg:&CurfewConfig, offset:i32, ts:i64)->bool {
    if !cfg.schedule_enabled { return false; }
    let Some(time)=chrono::DateTime::from_timestamp(ts.saturating_add((offset as i64)*3600),0) else {return false};
    let today=time.weekday().number_from_monday() as u8;
    let yesterday=if today==1 {7} else {today-1};
    let minute=(time.hour()*60+time.minute()) as u16;
    cfg.windows.iter().any(|w| if w.start_minute<w.end_minute {
        w.weekdays.contains(&today) && minute>=w.start_minute && minute<w.end_minute
    } else if w.start_minute>w.end_minute {
        (w.weekdays.contains(&today) && minute>=w.start_minute) || (w.weekdays.contains(&yesterday) && minute<w.end_minute)
    } else { false })
}

fn next_change(cfg:&CurfewConfig,offset:i32,now:i64)->i64 {
    let current=scheduled(cfg,offset,now);
    let mut next=now.div_euclid(60)*60+60;
    for _ in 0..(8*24*60) { if scheduled(cfg,offset,next)!=current {return next} next+=60; }
    i64::MAX
}

fn restricted(permissions:&Value)->AppResult<Value> {
    let mut result=permissions.as_object().cloned().ok_or_else(||AppError::Telegram("Telegram 未返回群默认权限，无法安全开启宵禁".into()))?;
    for key in SEND { result.insert((*key).into(),json!(false)); }
    Ok(Value::Object(result))
}
fn equal_send(a:&Value,b:&Value)->bool { SEND.iter().all(|key| a.get(*key).and_then(Value::as_bool).unwrap_or(false)==b.get(*key).and_then(Value::as_bool).unwrap_or(false)) }
fn restore(current:&Value,original:&Value)->AppResult<Value> {
    let mut result=current.as_object().cloned().ok_or_else(||AppError::Telegram("Telegram 未返回群默认权限".into()))?;
    for key in SEND { result.insert((*key).into(), json!(original.get(*key).and_then(Value::as_bool).unwrap_or(false))); }
    Ok(Value::Object(result))
}

#[derive(Debug, Clone, Copy)]
pub struct CurfewOutcome { pub active: bool, pub changed: bool }

pub async fn reconcile(state:&AppState, group:&GroupRecord, manual:Option<bool>)->AppResult<bool> {
    Ok(reconcile_detailed(state,group,manual).await?.active)
}

pub async fn reconcile_detailed(state:&AppState, group:&GroupRecord, manual:Option<bool>)->AppResult<CurfewOutcome> {
    if !group.is_active || group.settings.removed_from_management || !matches!(group.chat_type.as_str(),"group"|"supergroup") {return Err(AppError::BadRequest("群组未启用或不是 Telegram 群组".into()));}
    let bot=state.storage.get_bot(&group.bot_id).await?.filter(|b|b.is_active).ok_or_else(||AppError::BadRequest("机器人未启用".into()))?;
    let now=Utc::now().timestamp(); let token=Uuid::new_v4().to_string();
    if !state.storage.claim_curfew(&group.id,&bot.id,group.tg_chat_id,&token,now).await? {return Err(AppError::Conflict("该群宵禁正由其他 Bot 管理或操作正在进行".into()));}
    let result=async {
        let mut record=state.storage.get_curfew_state(group.tg_chat_id).await?.ok_or_else(||AppError::Storage("宵禁状态不存在".into()))?;
        let previous_phase=record.phase.clone();
        if let Some(value)=manual {
            record.override_value=Some(i64::from(value));
            record.override_until=Some(next_change(&group.settings.curfew,group.settings.timezone_offset_hours,now));
            state.storage.save_curfew_state(&record).await?;
        }
        // A manual choice made while no schedule existed must not suppress a
        // newly configured schedule indefinitely.
        if manual.is_none() && record.override_until==Some(i64::MAX) && group.settings.curfew.schedule_enabled && next_change(&group.settings.curfew,group.settings.timezone_offset_hours,now)!=i64::MAX {
            record.override_value=None; record.override_until=None;
        }
        let wanted=if record.override_until.is_some_and(|until|until>now) { record.override_value==Some(1) } else {
            record.override_value=None; record.override_until=None;
            scheduled(&group.settings.curfew,group.settings.timezone_offset_hours,now)
        };
        if record.phase=="off" && !wanted {record.last_error.clear();state.storage.save_curfew_state(&record).await?;return Ok(CurfewOutcome{active:false,changed:false})}
        let tg=state.tg_client(&bot)?;
        let info=tg.get_chat_full(group.tg_chat_id).await?;
        if info.chat.id!=group.tg_chat_id {return Err(AppError::Conflict("Telegram 返回的群组不匹配".into()));}
        let current=info.permissions.ok_or_else(||AppError::Telegram("Telegram 未返回群默认权限，无法安全恢复".into()))?;
        if record.phase=="off" && wanted {
            let applied=restricted(&current)?;
            record.original_json=current.to_string();record.applied_json=applied.to_string();record.phase="prepared".into();
            state.storage.save_curfew_state(&record).await?;
        }
        let original:Value=serde_json::from_str(&record.original_json).map_err(|_|AppError::Storage("宵禁原始权限快照无效".into()))?;
        let applied:Value=serde_json::from_str(&record.applied_json).map_err(|_|AppError::Storage("宵禁权限快照无效".into()))?;
        if wanted {
            if record.phase=="on" && !equal_send(&current,&applied) { return Err(AppError::Conflict("群发言权限已被其他管理员更改，请检查宵禁状态".into())); }
            if !equal_send(&current,&original) && !equal_send(&current,&applied) {return Err(AppError::Conflict("群发言权限已被其他管理员更改，请检查后处理".into()));}
            if !equal_send(&current,&applied) && !tg.set_chat_permissions(group.tg_chat_id,&restricted(&current)?).await? {return Err(AppError::Telegram("Telegram 未确认开启宵禁".into()));}
            record.phase="on".into();
        } else {
            // A previous restore may have succeeded even if its response or
            // the subsequent database write was lost. Treat the original
            // permissions as an already-completed restore.
            if !equal_send(&current,&applied) && !equal_send(&current,&original) {return Err(AppError::Conflict("群发言权限已被其他管理员更改，已停止自动恢复以避免覆盖".into()));}
            if !equal_send(&current,&original) && !tg.set_chat_permissions(group.tg_chat_id,&restore(&current,&original)?).await? {return Err(AppError::Telegram("Telegram 未确认解除宵禁".into()));}
            record.phase="off".into();record.original_json.clear();record.applied_json.clear();
        }
        record.last_error.clear();state.storage.save_curfew_state(&record).await?;
        Ok(CurfewOutcome{active:wanted,changed:previous_phase=="prepared" || (previous_phase=="on")!=wanted})
    }.await;
    if let Err(ref error)=result {
        if let Ok(Some(mut record))=state.storage.get_curfew_state(group.tg_chat_id).await { if record.lease_token==token {record.last_error=error.to_string();let _=state.storage.save_curfew_state(&record).await;} }
    }
    let _=state.storage.release_curfew(group.tg_chat_id,&token).await;
    result
}

/// Public status announcements intentionally bypass the private command
/// response client; the whole group needs to see the current state.
pub async fn announce_status(state:&AppState,group:&GroupRecord,active:bool,thread_id:Option<i64>)->AppResult<()> {
    let bot=state.storage.get_bot(&group.bot_id).await?.filter(|bot|bot.is_active).ok_or_else(||AppError::BadRequest("机器人未启用".into()))?;
    let cfg=&group.settings.curfew;
    let template=if active {&cfg.start_notice} else {&cfg.end_notice};
    let text=template.replace("{start_command}",&cfg.start_command).replace("{end_command}",&cfg.end_command);
    if text.trim().is_empty() { return Err(AppError::BadRequest("宵禁状态公告不能为空".into())); }
    state.tg_client(&bot)?.send_message(group.tg_chat_id,&text,None,None,None,thread_id).await?;
    Ok(())
}

pub async fn handle_command(state:&AppState,bot:&BotRecord,group:&GroupRecord,tg:&TelegramClient,msg:&Message,sender:Option<&User>,anonymous:bool)->AppResult<bool> {
    let cfg=&group.settings.curfew;
    let text=msg.text.as_deref().unwrap_or("").trim();
    let matches=|command:&str| !command.is_empty() && (text.eq_ignore_ascii_case(command) || (!bot.username.is_empty() && (text.eq_ignore_ascii_case(&format!("@{} {}",bot.username.trim_start_matches('@'),command)) || (command.starts_with('/') && text.eq_ignore_ascii_case(&format!("{}@{}",command,bot.username.trim_start_matches('@')))))));
    let desired=if matches(&cfg.start_command) {true} else if matches(&cfg.end_command) {false} else {return Ok(false)};
    let ok=if anonymous {crate::engine::admin_group::is_anonymous_group_admin_message(msg)} else if let Some(user)=sender.filter(|u|!u.is_bot && u.id>0) {tg.get_chat_member(group.tg_chat_id,user.id).await.is_ok_and(|role| role.user.id==user.id && matches!(role.status.as_str(),"creator"|"administrator"))} else {false};
    if !ok {if !anonymous {let _=tg.send_message(group.tg_chat_id,"仅群管理员可以操作宵禁。",None,None,Some(msg.message_id),msg.message_thread_id).await;} return Ok(true)}
    if !matches!(crate::engine::admin_group::parse_group_message_command(msg,&bot.username),crate::engine::admin_group::ParsedGroupCommand::Command{..}) {
        if let Err(error)=crate::engine::scheduler::schedule_command_deletion(state,bot,msg).await {
            tracing::warn!(group_id=%group.id,error=%error,"Could not schedule curfew command deletion");
        }
    }
    if !cfg.commands_enabled {
        let text="宵禁群内指令尚未启用，请在后台「群宵禁管理」中启用并保存。";
        if anonymous {let _=state.tg_client(bot)?.send_message(group.tg_chat_id,text,None,None,None,msg.message_thread_id).await;}
        else {let _=tg.send_message(group.tg_chat_id,text,None,None,Some(msg.message_id),msg.message_thread_id).await;}
        return Ok(true)
    }
    match reconcile_detailed(state,group,Some(desired)).await {
        Ok(result) => if let Err(error)=announce_status(state,group,result.active,msg.message_thread_id).await {
            tracing::warn!(group_id=%group.id,error=%error,"Curfew changed but public announcement failed");
            if !anonymous {let _=tg.send_message(group.tg_chat_id,"宵禁状态已变更，但群内公告发送失败，请检查机器人发言权限。",None,None,Some(msg.message_id),msg.message_thread_id).await;}
        },
        Err(error) => {
            tracing::warn!(group_id=%group.id,error=%error,"Curfew command failed");
            if anonymous {let _=state.tg_client(bot)?.send_message(group.tg_chat_id,"⚠️ 宵禁操作未完成，请管理员检查后台状态和机器人权限。",None,None,None,msg.message_thread_id).await;}
            else {let _=tg.send_message(group.tg_chat_id,&format!("宵禁操作失败：{error}"),None,None,Some(msg.message_id),msg.message_thread_id).await;}
        }
    }
    Ok(true)
}

pub async fn run_schedules(state:&AppState)->AppResult<()> {
    for group in state.storage.list_groups(None,None).await? {
        if group.is_active && !group.settings.removed_from_management && (group.settings.curfew.schedule_enabled || group.settings.curfew.commands_enabled) {
            match reconcile_detailed(state,&group,None).await {
                Ok(result) if result.changed => if let Err(error)=announce_status(state,&group,result.active,None).await {tracing::warn!(group_id=%group.id,error=%error,"Scheduled curfew announcement failed");},
                Ok(_) => {},
                Err(error) => tracing::warn!(group_id=%group.id,error=%error,"Curfew reconciliation failed"),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::CurfewWindow;
    #[test]
    fn scheduled_windows_cover_overnight_and_week_boundaries() {
        let cfg=CurfewConfig{schedule_enabled:true,windows:vec![CurfewWindow{weekdays:vec![1],start_minute:22*60,end_minute:7*60}],..Default::default()};
        let at=|s:&str|chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        assert!(!scheduled(&cfg,8,at("2026-12-07T13:59:00Z")));
        assert!(scheduled(&cfg,8,at("2026-12-07T14:00:00Z")));
        assert!(scheduled(&cfg,8,at("2026-12-07T22:59:00Z")));
        assert!(!scheduled(&cfg,8,at("2026-12-07T23:00:00Z")));
        assert_eq!(next_change(&cfg,8,at("2026-12-07T15:00:00Z")),at("2026-12-07T23:00:00Z"));
    }

    #[test]
    fn legacy_default_commands_are_migrated_but_explicit_custom_pairs_are_preserved() {
        let defaults:CurfewConfig=serde_json::from_value(json!({})).unwrap();
        assert_eq!((&*defaults.start_command,&*defaults.end_command),("下课","上课"));
        let legacy:CurfewConfig=serde_json::from_value(json!({"commands_enabled":true,"start_command":"上课","end_command":"下课"})).unwrap();
        assert!(legacy.commands_enabled);
        assert_eq!((&*legacy.start_command,&*legacy.end_command),("下课","上课"));
        assert_eq!(serde_json::to_value(&legacy).unwrap()["command_mapping_version"],1);
        let custom:CurfewConfig=serde_json::from_value(json!({"start_command":"关群","end_command":"开群"})).unwrap();
        assert_eq!((&*custom.start_command,&*custom.end_command),("关群","开群"));
        let explicit:CurfewConfig=serde_json::from_value(json!({"command_mapping_version":1,"start_command":"上课","end_command":"下课"})).unwrap();
        assert_eq!((&*explicit.start_command,&*explicit.end_command),("上课","下课"));
    }
}
