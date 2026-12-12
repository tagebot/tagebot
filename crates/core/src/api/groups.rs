use crate::api::middleware::{ensure_group_access, AuthUser};
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, AutoReplyRule, BroadcastTask, FilterRule, GroupBotCommandConfig, GroupSettings};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use uuid::Uuid;

pub async fn get_group_commands(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let (group, _) = ensure_group_access(&state, &auth, &id).await?;
    let commands = crate::engine::group_bot_command_catalog()
        .into_iter()
        .map(|command| {
            let visibility = crate::engine::group_bot_command_visibility(&group.settings.bot_commands, &command.command);
            json!({"command":command.command,"description":command.description,"visibility":visibility})
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({"ok":true,"commands":commands})))
}

#[derive(Deserialize)]
pub struct UpdateGroupCommandsReq {
    #[serde(default)]
    pub visibility: std::collections::BTreeMap<String, String>,
}

pub async fn update_group_commands(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateGroupCommandsReq>,
) -> AppResult<Json<Value>> {
    let command_lock = crate::engine::lottery::acquire_command_config_lock(&id)?;
    let (mut group, bot) = ensure_group_access(&state, &auth, &id).await?;
    let config = GroupBotCommandConfig { visibility: req.visibility };
    crate::engine::validate_group_bot_command_visibility(&config)
        .map_err(|message| AppError::BadRequest(message.into()))?;
    group.settings.bot_commands = config;
    state.storage.update_group_settings(&id, &group.settings).await?;
    drop(command_lock);

    let warning = match state.tg_client(&bot) {
        Ok(tg) => match crate::engine::sync_group_bot_commands(&tg, group.tg_chat_id, &group.settings.bot_commands).await {
            Ok(()) => None,
            Err(error) => {
                tracing::warn!(group_id=%id,error=%error,"Group command visibility saved but Telegram sync failed");
                Some("指令可见范围已保存，但 Telegram 菜单同步失败；可点击“同步指令菜单”重试。")
            }
        },
        Err(error) => {
            tracing::warn!(group_id=%id,error=%error,"Group command visibility saved but Telegram client could not be created");
            Some("指令可见范围已保存，但 Telegram 菜单同步失败；请检查机器人配置后重试。")
        }
    };
    let _ = state.storage.add_audit_log(&AuditLog {
        id: Uuid::new_v4().to_string(), user_id: Some(auth.0.sub.clone()), username: auth.0.username.clone(),
        action: "group.commands.update".into(), target_type: "group".into(), target_id: id,
        detail: "Updated Telegram command visibility scopes".into(), created_at: Utc::now().timestamp(),
    }).await;
    Ok(Json(json!({"ok":true,"warning":warning})))
}

pub async fn sync_group_commands(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let (group, bot) = ensure_group_access(&state, &auth, &id).await?;
    let tg = state.tg_client(&bot)?;
    crate::engine::sync_group_bot_commands(&tg, group.tg_chat_id, &group.settings.bot_commands).await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Debug, Deserialize)]
pub struct GroupSettingsCopyMapping {
    pub source_group_id: String,
    pub target_group_id: String,
}

#[derive(Deserialize)]
pub struct CopyGroupSettingsReq {
    pub source_bot_id: String,
    pub target_bot_id: String,
    pub mappings: Vec<GroupSettingsCopyMapping>,
}

pub async fn copy_group_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CopyGroupSettingsReq>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    if req.mappings.is_empty() || req.mappings.len() > 50 {
        return Err(AppError::BadRequest("请选择 1 到 50 组群配置映射".into()));
    }
    let _source_bot = state.storage.get_bot(&req.source_bot_id).await?
        .ok_or_else(|| AppError::NotFound("源机器人不存在".into()))?;
    let target_bot = state.storage.get_bot(&req.target_bot_id).await?
        .ok_or_else(|| AppError::NotFound("目标机器人不存在".into()))?;

    let mut target_ids = HashSet::new();
    let mut prepared = Vec::with_capacity(req.mappings.len());
    for mapping in req.mappings {
        if mapping.source_group_id == mapping.target_group_id || !target_ids.insert(mapping.target_group_id.clone()) {
            return Err(AppError::BadRequest("目标群不可重复，且不能将群配置复制到自身".into()));
        }
        let source = state.storage.get_group(&mapping.source_group_id).await?
            .ok_or_else(|| AppError::NotFound("源群组不存在".into()))?;
        let target = state.storage.get_group(&mapping.target_group_id).await?
            .ok_or_else(|| AppError::NotFound("目标群组不存在".into()))?;
        if source.bot_id != req.source_bot_id || target.bot_id != req.target_bot_id {
            return Err(AppError::Forbidden("群组与所选源/目标机器人不匹配".into()));
        }
        if !matches!(source.chat_type.as_str(), "group" | "supergroup") || !matches!(target.chat_type.as_str(), "group" | "supergroup") {
            return Err(AppError::BadRequest("配置复制仅支持 Telegram 群组，不支持频道".into()));
        }
        if !target.is_active || target.settings.removed_from_management {
            return Err(AppError::BadRequest(format!("目标群「{}」尚未纳入管理或机器人不在群内", target.title)));
        }
        let mut settings = source.settings.clone();
        // Keep target credentials, active curfew policy, and custom-tag IDs
        // stable because these are tied to local secrets, Telegram state, and
        // existing member assignments.
        settings.ai_reply = target.settings.ai_reply.clone();
        settings.removed_from_management = false;
        settings.custom_user_tags = target.settings.custom_user_tags.clone();
        for tag in &source.settings.custom_user_tags {
            if !settings.custom_user_tags.iter().any(|existing| existing.id == tag.id) {
                settings.custom_user_tags.push(tag.clone());
            }
        }
        if state.storage.get_curfew_state(target.tg_chat_id).await?
            .is_some_and(|curfew| curfew.group_id == target.id && curfew.phase != "off")
        {
            settings.curfew = target.settings.curfew.clone();
        }
        settings.validate_points_levels().map_err(|message| AppError::BadRequest(message.into()))?;
        settings.validate_level_content_permissions().map_err(|message| AppError::BadRequest(message.into()))?;
        settings.validate_custom_user_tags().map_err(|message| AppError::BadRequest(message.into()))?;
        crate::engine::validate_group_bot_command_visibility(&settings.bot_commands)
            .map_err(|message| AppError::BadRequest(message.into()))?;
        prepared.push((source, target, settings));
    }

    let now = Utc::now().timestamp();
    let mut copied = Vec::new();
    let mut failures = Vec::new();
    for (source, mut target, settings) in prepared {
        target.settings = settings;
        match state.storage.update_group_settings(&target.id, &target.settings).await {
            Ok(()) => {
                let warning = match state.tg_client(&target_bot) {
                    Ok(tg) => crate::engine::sync_group_bot_commands(&tg, target.tg_chat_id, &target.settings.bot_commands).await.err().map(|e| e.to_string()),
                    Err(error) => Some(error.to_string()),
                };
                if let Some(ref detail) = warning {
                    tracing::warn!(group_id=%target.id,error=%detail,"Copied group settings but Telegram command sync failed");
                }
                let _ = state.storage.add_audit_log(&AuditLog {
                    id: Uuid::new_v4().to_string(), user_id: Some(auth.0.sub.clone()), username: auth.0.username.clone(),
                    action: "group.settings.copy".into(), target_type: "group".into(), target_id: target.id.clone(),
                    detail: format!("Copied settings from group {} to {}", source.id, target.id), created_at: now,
                }).await;
                copied.push(json!({"source_group_id":source.id,"source_title":source.title,"target_group_id":target.id,"target_title":target.title,"command_sync_warning":warning}));
            }
            Err(error) => failures.push(json!({"source_group_id":source.id,"source_title":source.title,"target_group_id":target.id,"target_title":target.title,"error":error.to_string()})),
        }
    }
    Ok(Json(json!({"ok":failures.is_empty(),"copied":copied,"failures":failures})))
}

#[derive(Deserialize)]
pub struct ListGroupsQuery {
    pub bot_id: Option<String>,
}

pub async fn list_groups(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListGroupsQuery>,
) -> AppResult<Json<Value>> {
    let groups: Vec<_> = state
        .storage
        .list_groups(q.bot_id.as_deref(), auth.owner_scope())
        .await?.into_iter().filter(|group| !group.settings.removed_from_management).collect();
    let bots = state.storage.list_bots(auth.owner_scope()).await?;
    let bot_names: std::collections::HashMap<_, _> = bots.into_iter().map(|b| (b.id, (b.name, b.username))).collect();
    let groups: Vec<Value> = groups.into_iter().map(|group| {
        let bot = bot_names.get(&group.bot_id);
        let mut value = serde_json::to_value(redact_group(group)).unwrap_or(Value::Null);
        value["bot_name"] = json!(bot.map(|b| b.0.as_str()).unwrap_or(""));
        value["bot_username"] = json!(bot.map(|b| b.1.as_str()).unwrap_or(""));
        value
    }).collect();
    Ok(Json(json!({ "ok": true, "groups": groups })))
}

pub async fn get_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let (group, _) = ensure_group_access(&state, &auth, &id).await?;
    Ok(Json(json!({ "ok": true, "group": redact_group(group) })))
}

pub(crate) fn redact_group(mut group: crate::models::GroupRecord) -> crate::models::GroupRecord {
    group.settings.ai_reply.api_key_encrypted.clear();
    group
}

#[derive(Deserialize)]
pub struct AiSettingsReq {
    enabled: bool, endpoint: String, model: String, system_prompt: String,
    #[serde(default)] api_key: Option<String>,
    #[serde(default)] clear_api_key: bool,
    #[serde(default = "default_ai_cooldown")] cooldown_seconds: u64,
}
fn default_ai_cooldown()->u64 {10}

pub async fn get_ai_settings(State(state):State<AppState>,auth:AuthUser,Path(id):Path<String>)->AppResult<Json<Value>> {
    let (group,_)=ensure_group_access(&state,&auth,&id).await?;
    let cfg=group.settings.ai_reply;
    Ok(Json(json!({"ok":true,"settings":{"enabled":cfg.enabled,"endpoint":cfg.endpoint,"model":cfg.model,"system_prompt":cfg.system_prompt,"cooldown_seconds":cfg.cooldown_seconds,"has_api_key":!cfg.api_key_encrypted.is_empty()}})))
}

pub async fn set_ai_settings(State(state):State<AppState>,auth:AuthUser,Path(id):Path<String>,Json(req):Json<AiSettingsReq>)->AppResult<Json<Value>> {
    ensure_group_access(&state,&auth,&id).await?;
    let _lock=crate::engine::lottery::acquire_command_config_lock(&id)?;
    let (mut group,_)=ensure_group_access(&state,&auth,&id).await?;
    let endpoint=req.endpoint.trim(); let model=req.model.trim(); let prompt=req.system_prompt.trim();
    if (!endpoint.is_empty() && (!endpoint.starts_with("https://") || endpoint.len()>1024 || endpoint.chars().any(char::is_whitespace))) || model.len()>200 || prompt.chars().count()>4000 || !(1..=3600).contains(&req.cooldown_seconds) {
        return Err(AppError::BadRequest("AI 接口须使用 HTTPS，模型、系统设定或冷却时间不符合要求".into()));
    }
    let supplied=req.api_key.as_deref().map(str::trim).filter(|key|!key.is_empty());
    if supplied.is_some_and(|key|key.len()>4096 || key.contains(['\r','\n'])) {return Err(AppError::BadRequest("API 密钥格式无效".into()));}
    let old=&group.settings.ai_reply;
    if endpoint!=old.endpoint && !old.api_key_encrypted.is_empty() && supplied.is_none() && !req.clear_api_key {
        return Err(AppError::BadRequest("更换接口地址时请重新填写密钥或清除原密钥".into()));
    }
    let encrypted=if let Some(key)=supplied {crate::crypto::encrypt_aes_gcm(&state.app_secret,key)?} else if req.clear_api_key {String::new()} else {old.api_key_encrypted.clone()};
    if req.enabled && (endpoint.is_empty() || model.is_empty() || prompt.is_empty() || encrypted.is_empty()) {return Err(AppError::BadRequest("启用 AI 时须配置接口、模型、系统设定和密钥".into()));}
    group.settings.ai_reply=crate::models::AiReplyConfig{enabled:req.enabled,endpoint:endpoint.into(),model:model.into(),system_prompt:prompt.into(),api_key_encrypted:encrypted,cooldown_seconds:req.cooldown_seconds};
    state.storage.update_group_settings(&id,&group.settings).await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
pub struct AiTestReq { pub question:String }
pub async fn test_ai_settings(State(state):State<AppState>,auth:AuthUser,Path(id):Path<String>,Json(req):Json<AiTestReq>)->AppResult<Json<Value>> {
    let (group,_)=ensure_group_access(&state,&auth,&id).await?;
    let cfg=&group.settings.ai_reply;
    let question=req.question.trim();
    if question.is_empty() || question.chars().count()>2000 || cfg.endpoint.is_empty() || cfg.model.is_empty() || cfg.system_prompt.is_empty() || cfg.api_key_encrypted.is_empty() {
        return Err(AppError::BadRequest("请先保存完整的 AI 配置，并填写不超过 2000 字的测试问题".into()));
    }
    let answer=crate::engine::ai_reply::complete(&state,cfg,question).await?;
    Ok(Json(json!({"ok":true,"answer":answer,"enabled":cfg.enabled})))
}

pub async fn get_curfew(State(state):State<AppState>,auth:AuthUser,Path(id):Path<String>)->AppResult<Json<Value>> {
    let (group,_)=ensure_group_access(&state,&auth,&id).await?;
    let record=state.storage.get_curfew_state(group.tg_chat_id).await?;
    let result=match record {Some(s) if s.group_id==id => json!({"phase":s.phase,"last_error":s.last_error,"override_until":s.override_until}),Some(s) if s.phase!="off" => json!({"phase":"other_bot","last_error":"该 Telegram 群由其他 Bot 管理宵禁"}),_=>json!({"phase":"off","last_error":""})};
    Ok(Json(json!({"ok":true,"curfew":result})))
}

#[derive(Deserialize)]
pub struct CurfewAction { pub enabled:bool }
pub async fn set_curfew(State(state):State<AppState>,auth:AuthUser,Path(id):Path<String>,Json(action):Json<CurfewAction>)->AppResult<Json<Value>> {
    let (group,_)=ensure_group_access(&state,&auth,&id).await?;
    if action.enabled && !group.settings.curfew.commands_enabled && !group.settings.curfew.schedule_enabled {return Err(AppError::BadRequest("请先启用并保存宵禁配置".into()));}
    let result=crate::engine::curfew::reconcile_detailed(&state,&group,Some(action.enabled)).await?;
    let warning=match crate::engine::curfew::announce_status(&state,&group,result.active,None).await {
        Ok(())=>None,
        Err(error)=>{tracing::warn!(group_id=%group.id,error=%error,"Curfew changed but public announcement failed");Some("宵禁状态已变更，但群内公告发送失败，请检查机器人发言权限。")}
    };
    Ok(Json(json!({"ok":true,"active":result.active,"warning":warning})))
}

fn require_channel(group: &crate::models::GroupRecord) -> AppResult<()> {
    if group.chat_type != "channel" {
        return Err(AppError::BadRequest("此操作仅适用于频道".into()));
    }
    Ok(())
}

async fn channel_role(tg: &crate::telegram::TelegramClient, group: &crate::models::GroupRecord, bot: &crate::models::BotRecord) -> AppResult<crate::telegram::ChatMember> {
    let bot_id = if bot.tg_bot_id > 0 { bot.tg_bot_id } else { tg.get_me().await?.id };
    let role = tg.get_chat_member(group.tg_chat_id, bot_id).await?;
    if role.user.id != bot_id { return Err(AppError::Conflict("机器人身份不一致".into())); }
    Ok(role)
}

fn can_edit_channel(role: &crate::telegram::ChatMember) -> bool {
    role.status == "creator" || (role.status == "administrator" && role.can_change_info)
}

pub async fn get_channel(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let (group, bot) = ensure_group_access(&state, &auth, &id).await?;
    require_channel(&group)?;
    let tg = state.tg_client(&bot)?;
    let info = tg.get_chat_full(group.tg_chat_id).await?;
    if info.chat.id != group.tg_chat_id || info.chat.chat_type != "channel" {
        return Err(AppError::Conflict("Telegram 返回的频道身份不一致".into()));
    }
    let role = channel_role(&tg, &group, &bot).await?;
    Ok(Json(json!({"ok":true,"channel":info,"bot_role":role.status,"can_edit":can_edit_channel(&role)})))
}

pub async fn remove_group(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let (group, bot) = ensure_group_access(&state, &auth, &id).await?;
    if group.chat_type != "channel" && group.is_active {
        return Err(AppError::BadRequest("只能移除频道或机器人已退出的群组".into()));
    }
    if !state.storage.set_group_removed(&bot.id, &group.id, true).await? {
        return Err(AppError::Conflict("群组或频道状态已变化，请刷新后重试".into()));
    }
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
pub struct ChannelTextReq { pub text: String }

pub async fn update_channel_title(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>, Json(req): Json<ChannelTextReq>) -> AppResult<Json<Value>> {
    let (mut group, bot) = ensure_group_access(&state, &auth, &id).await?;
    require_channel(&group)?;
    let title = req.text.trim();
    if title.is_empty() || title.chars().count() > 128 { return Err(AppError::BadRequest("频道名称须为 1 至 128 个字符".into())); }
    let tg = state.tg_client(&bot)?;
    if !can_edit_channel(&channel_role(&tg, &group, &bot).await?) { return Err(AppError::Forbidden("机器人需要频道管理员的修改信息权限".into())); }
    if !tg.set_chat_title(group.tg_chat_id, title).await? { return Err(AppError::Telegram("频道名称更新失败".into())); }
    group.title = title.to_owned();
    group.updated_at = Utc::now().timestamp();
    state.storage.upsert_group(&group).await?;
    Ok(Json(json!({"ok":true})))
}

pub async fn update_channel_description(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>, Json(req): Json<ChannelTextReq>) -> AppResult<Json<Value>> {
    let (group, bot) = ensure_group_access(&state, &auth, &id).await?;
    require_channel(&group)?;
    if req.text.chars().count() > 255 { return Err(AppError::BadRequest("频道简介最多 255 个字符".into())); }
    let tg = state.tg_client(&bot)?;
    if !can_edit_channel(&channel_role(&tg, &group, &bot).await?) { return Err(AppError::Forbidden("机器人需要频道管理员的修改信息权限".into())); }
    if !tg.set_chat_description(group.tg_chat_id, &req.text).await? { return Err(AppError::Telegram("频道简介更新失败".into())); }
    Ok(Json(json!({"ok":true})))
}

pub async fn update_group_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(mut settings): Json<GroupSettings>,
) -> AppResult<Json<Value>> {
    ensure_group_access(&state, &auth, &id).await?;
    let command_lock = crate::engine::lottery::acquire_command_config_lock(&id)?;
    let (existing_group, bot) = ensure_group_access(&state, &auth, &id).await?;
    // AI credentials and policy can only be changed through their dedicated API.
    settings.ai_reply = existing_group.settings.ai_reply.clone();
    crate::engine::validate_group_bot_command_visibility(&settings.bot_commands)
        .map_err(|message| AppError::BadRequest(message.into()))?;
    // The removal flag is controlled exclusively by channel management.
    settings.removed_from_management = false;
    settings.validate_points_levels().map_err(|message| AppError::BadRequest(message.into()))?;
    settings.validate_level_content_permissions().map_err(|message| AppError::BadRequest(message.into()))?;
    let curfew=&settings.curfew;
    if [&curfew.start_notice,&curfew.end_notice].iter().any(|notice|notice.trim().is_empty() || notice.chars().count()>1000) {return Err(AppError::BadRequest("宵禁开启和解除公告均需填写，且不能超过 1000 字".into()));}
    if curfew.windows.len()>20 || curfew.windows.iter().any(|w| w.weekdays.is_empty() || w.weekdays.iter().any(|d| !(1..=7).contains(d)) || w.start_minute>=1440 || w.end_minute>=1440 || w.start_minute==w.end_minute) || (curfew.schedule_enabled && (curfew.windows.is_empty() || !(-12..=14).contains(&settings.timezone_offset_hours))) { return Err(AppError::BadRequest("宵禁时段、星期或群组时区无效".into())); }
    if !curfew.schedule_enabled && !curfew.commands_enabled && state.storage.get_curfew_state(existing_group.tg_chat_id).await?.is_some_and(|s|s.group_id==id && s.phase!="off") { return Err(AppError::Conflict("请先解除当前宵禁，再停用宵禁功能".into())); }
    if curfew.commands_enabled {
        let mut validation_group=existing_group.clone(); validation_group.settings=settings.clone(); validation_group.settings.curfew.commands_enabled=false;
        let start=crate::engine::lottery::validate_join_command(&state,&validation_group,&curfew.start_command,None).await?;
        let end=crate::engine::lottery::validate_join_command(&state,&validation_group,&curfew.end_command,None).await?;
        if start.is_empty() || end.is_empty() || start.eq_ignore_ascii_case(&end) {return Err(AppError::BadRequest("宵禁开启和解除指令必须非空且不同".into()));}
    }
    if settings.level_content_permissions.enabled {
        let mut validation_group = existing_group.clone();
        validation_group.settings = settings.clone();
        validation_group.settings.level_content_permissions.enabled = false;
        let add = crate::engine::lottery::validate_join_command(&state, &validation_group, &settings.level_content_permissions.whitelist_add_command, None).await?;
        let remove = crate::engine::lottery::validate_join_command(&state, &validation_group, &settings.level_content_permissions.whitelist_remove_command, None).await?;
        if add.is_empty() || remove.is_empty() || add.eq_ignore_ascii_case(&remove) { return Err(AppError::BadRequest("白名单添加和移除指令必须非空且不同".into())); }
        let commands = [&settings.checkin_keyword, &settings.checkin_rank_command, &settings.checkin_calendar_command, &settings.lottery.query_command, &settings.report.command];
        if commands.iter().any(|cmd| crate::engine::lottery::normalize_join_command(cmd).ok().is_some_and(|c| c.eq_ignore_ascii_case(&add) || c.eq_ignore_ascii_case(&remove))) { return Err(AppError::BadRequest("白名单指令不能与签到、举报或抽奖查询指令重复".into())); }
    }
    settings.validate_custom_user_tags().map_err(|message| AppError::BadRequest(message.into()))?;
    crate::engine::pipeline::validate_report_command(&settings)?;
    let private_invite_aliases = ["邀请", "邀请链接", "专属邀请", "invite", "/invite", "/invitelink", "/invitetop"];
    let group_commands = [
        settings.checkin_keyword.as_str(), settings.checkin_rank_command.as_str(),
        settings.checkin_calendar_command.as_str(), settings.lottery.query_command.as_str(),
    ];
    if group_commands.iter().any(|command| private_invite_aliases.iter().any(|alias| command.trim().eq_ignore_ascii_case(alias))) {
        return Err(AppError::BadRequest("邀请链接仅支持私聊获取，群内签到、抽奖查询口令不能设置为邀请命令".into()));
    }
    if settings.force_sub.enabled {
        if settings.force_sub.required_chats.is_empty() {
            return Err(AppError::BadRequest("启用强制关注时请至少添加一个目标频道或群组".into()));
        }
        let mut chat_ids = HashSet::new();
        for chat in &settings.force_sub.required_chats {
            if !(-9_007_199_254_740_991..=-1).contains(&chat.chat_id) || !chat_ids.insert(chat.chat_id) {
                return Err(AppError::BadRequest("强制关注目标 ID 需为不重复的负数 Telegram 群组或频道 ID".into()));
            }
        }
    }
    // Changing a group command must not turn a familiar non-paying action into
    // an enrollment command for an already running paid activity.
    let group_commands=[&settings.checkin_keyword,&settings.checkin_rank_command,&settings.checkin_calendar_command,
        &settings.lottery.query_command,&settings.report.command];
    for lottery in state.storage.list_lotteries(Some(&id),None).await? {
        if lottery.status!="active" || lottery.conditions.join_command.is_empty() {continue;}
        let command=crate::engine::lottery::normalize_join_command(&lottery.conditions.join_command)?;
        if group_commands.iter().any(|value|crate::engine::lottery::normalize_join_command(value).ok().as_deref()==Some(command.as_str())) {
            return Err(AppError::Conflict(format!("群指令与进行中的抽奖「{}」报名口令重复，请先修改该活动口令",lottery.title)));
        }
    }
    state.storage.update_group_settings(&id, &settings).await?;
    drop(command_lock);
    let mut warnings: Vec<String> = Vec::new();
    if settings.bot_commands != existing_group.settings.bot_commands {
        match state.tg_client(&bot) {
            Ok(tg) => if let Err(error) = crate::engine::sync_group_bot_commands(&tg, existing_group.tg_chat_id, &settings.bot_commands).await {
                tracing::warn!(group_id=%id,error=%error,"Group settings saved but Telegram command menu sync failed");
                warnings.push("群组配置已保存，但 Telegram 指令菜单同步失败；可在指令设置中重试。".to_string());
            },
            Err(error) => {
                tracing::warn!(group_id=%id,error=%error,"Group settings saved but Telegram client initialization failed");
                warnings.push("群组配置已保存，但 Telegram 指令菜单同步失败；请检查机器人配置后重试。".to_string());
            }
        }
    }
    if settings.telegram_level_tags_enabled {
        if let Err(error) = state.storage.save_level_sync_job(&id, 0, Utc::now().timestamp(), None).await {
            tracing::warn!(group_id=%id,error=%error,"Level settings saved but tag sync could not be scheduled");
            warnings.push("等级规则已保存，但标签同步任务未能启动，请重新保存或使用成员单独同步。".to_string());
        }
    }
    settings.ai_reply.api_key_encrypted.clear();
    let warning = if warnings.is_empty() { None } else { Some(warnings.join("；")) };
    Ok(Json(json!({ "ok": true, "settings": settings, "warning":warning })))
}

#[derive(Deserialize)]
pub struct ForceSubCheckReq { pub chat_id: i64 }

/// Read-only diagnostic for a configured (or being configured) target chat.
pub async fn check_force_sub_target(
    State(state): State<AppState>, auth: AuthUser, Path(group_id): Path<String>, Json(req): Json<ForceSubCheckReq>,
) -> AppResult<Json<Value>> {
    let (_, bot) = ensure_group_access(&state, &auth, &group_id).await?;
    if !(-9_007_199_254_740_991..=-1).contains(&req.chat_id) {
        return Err(AppError::BadRequest("请输入负数 Telegram 频道或群组 ID".into()));
    }
    let tg = state.tg_client(&bot)?;
    let bot_id = if bot.tg_bot_id > 0 { Some(bot.tg_bot_id) } else { tg.get_me().await.ok().map(|u| u.id).filter(|id| *id > 0) };
    let role = match bot_id { Some(id) => tg.get_chat_member(req.chat_id, id).await.ok().filter(|m| m.user.id == id), None => None };
    let (status, message) = match role.as_ref().map(|m| m.status.as_str()) {
        Some("creator" | "administrator") => ("ready", "机器人是目标频道/群组管理员，可核验成员状态。"),
        Some(_) => ("not_admin", "机器人不是目标频道/群组管理员，请将机器人添加并设为管理员。"),
        None => ("unavailable", "无法访问目标频道/群组，请核对完整负数 ID、机器人是否加入及网络连接。"),
    };
    Ok(Json(json!({"ok":true,"status":status,"message":message,"chat_id":req.chat_id})))
}

pub async fn list_filters(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &id).await?;
    let rules = state.storage.list_filter_rules(&id).await?;
    Ok(Json(json!({ "ok": true, "rules": rules })))
}

#[derive(Deserialize)]
pub struct CreateFilterReq {
    pub name: String,
    pub pattern: String,
    #[serde(default)]
    pub is_regex: bool,
    #[serde(default = "default_action")]
    pub action: String,
    #[serde(default = "default_mute")]
    pub mute_seconds: i64,
    #[serde(default)]
    pub reply_text: String,
}

fn default_action() -> String {
    "delete".into()
}
fn default_mute() -> i64 {
    3600
}

pub async fn create_filter(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
    Json(req): Json<CreateFilterReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    if req.is_regex {
        regex::Regex::new(&req.pattern)
            .map_err(|e| AppError::BadRequest(format!("Invalid regex: {e}")))?;
    }
    let rule = FilterRule {
        id: Uuid::new_v4().to_string(),
        group_id,
        name: req.name,
        pattern: req.pattern,
        is_regex: req.is_regex,
        action: req.action,
        mute_seconds: req.mute_seconds,
        reply_text: req.reply_text,
        is_active: true,
        created_at: Utc::now().timestamp(),
    };
    state.storage.create_filter_rule(&rule).await?;
    Ok(Json(json!({ "ok": true, "rule": rule })))
}

pub async fn delete_filter(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, rule_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    if !state.storage.list_filter_rules(&group_id).await?.iter().any(|rule| rule.id == rule_id) {
        return Err(AppError::NotFound("规则不存在".into()));
    }
    state.storage.delete_filter_rule(&rule_id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn list_auto_replies(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let rules = state.storage.list_auto_replies(&group_id).await?;
    Ok(Json(json!({ "ok": true, "rules": rules })))
}

#[derive(Deserialize)]
pub struct CreateAutoReplyReq {
    pub keyword: String,
    #[serde(default = "default_match_type")]
    pub match_type: String,
    pub reply_text: String,
    #[serde(default)]
    pub delete_trigger: bool,
    #[serde(default)]
    pub delete_after_secs: i64,
    #[serde(default)]
    pub priority: i64,
}

fn default_match_type() -> String {
    "contains".into()
}

pub async fn create_auto_reply(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
    Json(req): Json<CreateAutoReplyReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    validate_auto_reply_req(&req)?;
    let rule = AutoReplyRule {
        id: Uuid::new_v4().to_string(),
        group_id,
        keyword: req.keyword,
        match_type: req.match_type,
        reply_text: req.reply_text,
        delete_trigger: req.delete_trigger,
        delete_after_secs: req.delete_after_secs,
        cooldown_secs: 10,
        priority: req.priority,
        is_active: true,
        created_at: Utc::now().timestamp(),
    };
    state.storage.create_auto_reply(&rule).await?;
    Ok(Json(json!({ "ok": true, "rule": rule })))
}

fn validate_auto_reply_req(req: &CreateAutoReplyReq) -> AppResult<()> {
    if req.keyword.trim().is_empty() {
        return Err(AppError::BadRequest("触发关键词不能为空".into()));
    }
    if req.reply_text.trim().is_empty() {
        return Err(AppError::BadRequest("回复内容不能为空".into()));
    }
    if !matches!(req.match_type.as_str(), "contains" | "exact" | "prefix" | "regex") {
        return Err(AppError::BadRequest("不支持的匹配方式".into()));
    }
    if req.delete_after_secs < 0 {
        return Err(AppError::BadRequest("自毁时间不能小于 0".into()));
    }
    if req.match_type == "regex" {
        regex::Regex::new(&req.keyword)
            .map_err(|e| AppError::BadRequest(format!("正则表达式无效: {e}")))?;
    }
    Ok(())
}

pub async fn update_auto_reply(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, rule_id)): Path<(String, String)>,
    Json(req): Json<CreateAutoReplyReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    validate_auto_reply_req(&req)?;

    let mut rule = state
        .storage
        .list_auto_replies(&group_id)
        .await?
        .into_iter()
        .find(|rule| rule.id == rule_id)
        .ok_or_else(|| AppError::NotFound("自动回复规则不存在".into()))?;
    rule.keyword = req.keyword.trim().to_string();
    rule.match_type = req.match_type;
    rule.reply_text = req.reply_text;
    rule.delete_trigger = req.delete_trigger;
    rule.delete_after_secs = req.delete_after_secs;
    rule.priority = req.priority;

    state.storage.update_auto_reply(&rule).await?;
    Ok(Json(json!({ "ok": true, "rule": rule })))
}

pub async fn delete_auto_reply(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, rule_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    if !state.storage.list_auto_replies(&group_id).await?.iter().any(|rule| rule.id == rule_id) {
        return Err(AppError::NotFound("规则不存在".into()));
    }
    state.storage.delete_auto_reply(&rule_id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn list_invites(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let invites = state.storage.list_invite_links(&group_id, 200).await?;
    Ok(Json(json!({ "ok": true, "invites": invites })))
}

pub async fn list_red_packets(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let packets = state.storage.list_red_packets(&group_id, 100).await?;
    Ok(Json(json!({ "ok": true, "red_packets": packets })))
}

#[derive(Deserialize)]
pub struct CreateBroadcastReq {
    pub bot_id: String,
    pub content: String,
    #[serde(default = "default_html")]
    pub parse_mode: String,
    pub target_group_ids: Vec<String>,
    pub topic_id: Option<i64>,
    #[serde(default)]
    pub test_only: bool,
}

fn default_html() -> String {
    "HTML".into()
}

pub async fn create_broadcast(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateBroadcastReq>,
) -> AppResult<Json<Value>> {
    if !auth.is_super_admin() {
        let sys = state.storage.get_system_settings().await?;
        if !sys.allow_tenant_broadcast {
            return Err(AppError::Forbidden("超级管理员已关闭普通管理员的多群广播权限".into()));
        }
    }
    let bot = state.storage.get_bot(&req.bot_id).await?.ok_or_else(|| AppError::NotFound("机器人不存在".into()))?;

    // Validate the entire audience before creating a task or sending anything.
    // This prevents a partially delivered broadcast when a later target is not
    // authorized and prevents duplicate IDs from delivering twice.
    if req.target_group_ids.is_empty() || req.content.trim().is_empty() {
        return Err(AppError::BadRequest("广播目标和内容不能为空".into()));
    }
    if req.test_only && req.target_group_ids.len() != 1 {
        return Err(AppError::BadRequest("测试发送每次只能选择一个目标群组".into()));
    }
    if req.topic_id.is_some_and(|topic_id| topic_id <= 0) {
        return Err(AppError::BadRequest("Forum Topic ID 必须是正整数".into()));
    }
    if !matches!(req.parse_mode.as_str(), "" | "HTML" | "Markdown" | "MarkdownV2") {
        return Err(AppError::BadRequest("消息解析模式仅支持 HTML、Markdown 或 MarkdownV2".into()));
    }
    let mut seen = HashSet::new();
    let mut targets = Vec::with_capacity(req.target_group_ids.len());
    for gid in &req.target_group_ids {
        if !seen.insert(gid) {
            return Err(AppError::BadRequest("广播目标不能重复".into()));
        }
        let (group, _) = ensure_group_access(&state, &auth, gid).await?;
        if group.bot_id != bot.id {
            return Err(AppError::Forbidden("目标群组不属于所选机器人".into()));
        }
        if !group.is_active {
            return Err(AppError::BadRequest(format!("目标「{}」中机器人当前未加入或未同步，请先恢复机器人状态", group.title)));
        }
        targets.push(group);
    }
    let tg = state.tg_client(&bot)?;

    let pm = if req.parse_mode.is_empty() { None } else { Some(req.parse_mode.as_str()) };
    if req.test_only {
        let group = &targets[0];
        let thread_id = req.topic_id.filter(|_| group.is_forum);
        let warning = if req.topic_id.is_some() && !group.is_forum {
            Some("目标不是 Forum 群，已忽略 Topic ID 并发送到主群".to_string())
        } else {
            None
        };
        let sent = tg.send_message(group.tg_chat_id, &req.content, pm, None, None, thread_id)
            .await
            .map_err(|error| AppError::Telegram(format!("向「{}」测试发送失败：{}", group.title, error)))?;
        return Ok(Json(json!({
            "ok": true,
            "test": true,
            "target": { "group_id": group.id, "title": group.title, "tg_chat_id": group.tg_chat_id },
            "message_id": sent.message_id,
            "warning": warning,
        })));
    }

    let mut task = BroadcastTask {
        id: Uuid::new_v4().to_string(),
        bot_id: bot.id.clone(),
        created_by: auth.0.username.clone(),
        content: req.content.clone(),
        parse_mode: req.parse_mode.clone(),
        target_group_ids: req.target_group_ids.clone(),
        topic_id: req.topic_id,
        status: "pending".to_string(),
        sent_count: 0,
        failed_count: 0,
        created_at: Utc::now().timestamp(),
    };
    state.storage.create_broadcast(&task).await?;

    let mut results = Vec::with_capacity(targets.len());
    for group in &targets {
        // Forum topic IDs are local to a forum. A topic value must never be
        // sent to an ordinary group or channel selected in the same broadcast.
        let thread_id = req.topic_id.filter(|_| group.is_forum);
        let warning = if req.topic_id.is_some() && !group.is_forum {
            Some("目标不是 Forum 群，已忽略 Topic ID 并发送到主群")
        } else {
            None
        };
        match tg
            .send_message(group.tg_chat_id, &req.content, pm, None, None, thread_id)
            .await
        {
            Ok(sent) => {
                task.sent_count += 1;
                results.push(json!({
                    "group_id": group.id,
                    "title": group.title,
                    "success": true,
                    "message_id": sent.message_id,
                    "warning": warning,
                }));
            }
            Err(error) => {
                task.failed_count += 1;
                results.push(json!({
                    "group_id": group.id,
                    "title": group.title,
                    "success": false,
                    "error": error.to_string(),
                    "topic_id": thread_id,
                    "warning": warning,
                }));
            }
        }
    }

    task.status = if task.failed_count == 0 {
        "sent".to_string()
    } else if task.sent_count > 0 {
        "partial".to_string()
    } else {
        "failed".to_string()
    };
    state.storage.update_broadcast(&task).await?;
    Ok(Json(json!({ "ok": true, "broadcast": task, "results": results })))
}

pub async fn list_broadcasts(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Value>> {
    let list = state.storage.list_broadcasts(auth.owner_scope(), 50).await?;
    Ok(Json(json!({ "ok": true, "broadcasts": list })))
}
