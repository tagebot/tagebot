use crate::api::middleware::{ensure_bot_access, ensure_group_access, AuthUser};
use crate::error::{AppError, AppResult};
use crate::models::{AutoReplyRule, BroadcastTask, FilterRule, GroupSettings};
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

#[derive(Deserialize)]
pub struct ListGroupsQuery {
    pub bot_id: Option<String>,
}

pub async fn list_groups(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListGroupsQuery>,
) -> AppResult<Json<Value>> {
    if let Some(bot_id) = q.bot_id.as_deref() {
        let _ = ensure_bot_access(&state, &auth, bot_id).await?;
    }
    let groups = state
        .storage
        .list_groups(q.bot_id.as_deref(), auth.owner_scope())
        .await?;
    Ok(Json(json!({ "ok": true, "groups": groups })))
}

pub async fn get_group(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let (group, _) = ensure_group_access(&state, &auth, &id).await?;
    Ok(Json(json!({ "ok": true, "group": group })))
}

pub async fn update_group_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(settings): Json<GroupSettings>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &id).await?;
    state.storage.update_group_settings(&id, &settings).await?;
    Ok(Json(json!({ "ok": true, "settings": settings })))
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
    if req.match_type == "regex" {
        regex::Regex::new(&req.keyword)
            .map_err(|e| AppError::BadRequest(format!("Invalid regex: {e}")))?;
    }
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
    let bot = ensure_bot_access(&state, &auth, &req.bot_id).await?;

    // Validate the entire audience before creating a task or sending anything.
    // This prevents a partially delivered broadcast when a later target is not
    // authorized and prevents duplicate IDs from delivering twice.
    if req.target_group_ids.is_empty() || req.content.trim().is_empty() {
        return Err(AppError::BadRequest("广播目标和内容不能为空".into()));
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
        targets.push(group);
    }
    let tg = state.tg_client(&bot)?;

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

    for group in &targets {
        let pm = if req.parse_mode.is_empty() {
            None
        } else {
            Some(req.parse_mode.as_str())
        };
        match tg
            .send_message(group.tg_chat_id, &req.content, pm, None, None, req.topic_id)
            .await
        {
            Ok(_) => task.sent_count += 1,
            Err(_) => task.failed_count += 1,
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
    Ok(Json(json!({ "ok": true, "broadcast": task })))
}

pub async fn list_broadcasts(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Value>> {
    let list = state.storage.list_broadcasts(auth.owner_scope(), 50).await?;
    Ok(Json(json!({ "ok": true, "broadcasts": list })))
}
