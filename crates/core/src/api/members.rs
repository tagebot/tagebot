use crate::api::middleware::{ensure_group_access, AuthUser};
use crate::engine::points::grant_points;
use crate::error::{AppError, AppResult};
use crate::models::AuditLog;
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
pub struct MemberQuery {
    pub search: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn sync_level_tag(State(state): State<AppState>, auth: AuthUser,
    Path((group_id, uid)): Path<(String,i64)>) -> AppResult<Json<Value>> {
    let (group,bot) = ensure_group_access(&state,&auth,&group_id).await?;
    let mut result = crate::engine::levels::sync_member(&state,&group,&bot,uid).await?;
    result["ok"] = json!(true);
    Ok(Json(result))
}

pub async fn list_members(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
    Query(q): Query<MemberQuery>,
) -> AppResult<Json<Value>> {
    let (group, _) = ensure_group_access(&state, &auth, &group_id).await?;
    let members = state
        .storage
        .list_members(
            &group_id,
            q.search.as_deref(),
            q.limit.unwrap_or(100).min(500),
            q.offset.unwrap_or(0),
        )
        .await?;
    let members: Vec<Value> = members.into_iter().map(|member| {
        let custom_tag_ids: Vec<&str> = group.settings.custom_user_tags.iter()
            .filter(|tag| member.custom_tag_ids.contains(&tag.id))
            .map(|tag| tag.id.as_str()).collect();
        let custom_tags: Vec<&str> = group.settings.custom_user_tags.iter()
            .filter(|tag| member.custom_tag_ids.contains(&tag.id))
            .map(|tag| tag.label.as_str()).collect();
        let mut value = serde_json::to_value(member).unwrap_or(Value::Null);
        value["custom_tag_ids"] = json!(custom_tag_ids);
        value["custom_tags"] = json!(custom_tags);
        value
    }).collect();
    Ok(Json(json!({ "ok": true, "members": members })))
}

#[derive(Deserialize)]
pub struct SetMemberTagsReq {
    #[serde(default)]
    pub tag_ids: Vec<String>,
}

/// Replace the custom application badges for one known member. The same
/// per-group configuration lock used by group settings prevents lost updates.
pub async fn set_member_custom_tags(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, tg_user_id)): Path<(String, i64)>,
    Json(req): Json<SetMemberTagsReq>,
) -> AppResult<Json<Value>> {
    if tg_user_id <= 0 {
        return Err(AppError::BadRequest("Telegram 用户 ID 无效".into()));
    }
    let _lock = crate::engine::lottery::acquire_command_config_lock(&group_id)?;
    let (group, bot) = ensure_group_access(&state, &auth, &group_id).await?;
    let Some(_member) = state.storage.get_member(&group_id, tg_user_id).await? else {
        return Err(AppError::NotFound("群成员档案不存在，请先同步或让成员在群内发言".into()));
    };
    let selected: HashSet<&str> = req.tag_ids.iter().map(String::as_str).collect();
    if selected.len() != req.tag_ids.len() {
        return Err(AppError::BadRequest("标签不能重复选择".into()));
    }
    if req.tag_ids.iter().any(|id| !group.settings.custom_user_tags.iter().any(|tag| tag.id == *id)) {
        return Err(AppError::BadRequest("所选标签不存在，请刷新后重试".into()));
    }
    let tag_ids = req.tag_ids.clone();
    state.storage.set_member_custom_tag_ids(&group_id, tg_user_id, &tag_ids).await?;
    let labels: Vec<&str> = group.settings.custom_user_tags.iter()
        .filter(|tag| selected.contains(tag.id.as_str())).map(|tag| tag.label.as_str()).collect();
    let warning=if group.settings.telegram_level_tags_enabled {
        match crate::engine::levels::sync_member(&state,&group,&bot,tg_user_id).await {
            Ok(result) if result["status"]=="skipped" => Some(result["reason"].as_str().unwrap_or("Telegram 标签同步已跳过").to_string()),
            Ok(_) => None,
            Err(error) => {
                let _=state.storage.save_level_sync_job(&group_id,0,Utc::now().timestamp()+30,Some(&error.to_string())).await;
                Some(format!("自定义标签已保存，但 Telegram 标签同步失败：{error}"))
            }
        }
    } else { None };
    Ok(Json(json!({ "ok": true, "custom_tags": labels, "tag_ids": tag_ids, "warning":warning })))
}

#[derive(Deserialize)]
pub struct AdjustPointsReq {
    pub delta: i64,
    #[serde(default)]
    pub remark: String,
}

pub async fn adjust_member_points(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, tg_user_id)): Path<(String, i64)>,
    Json(req): Json<AdjustPointsReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let remark = if req.remark.trim().is_empty() {
        format!("Web后台操作 ({})", auth.0.username)
    } else {
        req.remark.trim().to_string()
    };
    let balance = grant_points(
        &state,
        &group_id,
        tg_user_id,
        req.delta,
        "admin_adjust",
        &remark,
    )
    .await?;
    Ok(Json(json!({ "ok": true, "points": balance })))
}

#[derive(Deserialize)]
pub struct MemberActionReq {
    pub action: String, // mute | unmute | kick | ban | unban | whitelist | unwhitelist | reset_warns
    pub mute_minutes: Option<i64>,
}

pub async fn member_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, tg_user_id)): Path<(String, i64)>,
    Json(req): Json<MemberActionReq>,
) -> AppResult<Json<Value>> {
    let (group, bot) = ensure_group_access(&state, &auth, &group_id).await?;
    let mut member = state
        .storage
        .get_member(&group_id, tg_user_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Member not found".into()))?;

    let tg = state.tg_client(&bot)?;
    let now = Utc::now().timestamp();

    match req.action.as_str() {
        "mute" => {
            let mins = req.mute_minutes.unwrap_or(60).max(1);
            let _ = tg
                .restrict_chat_member(group.tg_chat_id, tg_user_id, false, Some(now + mins * 60))
                .await;
            member.is_muted = true;
        }
        "unmute" => {
            let _ = tg
                .restrict_chat_member(group.tg_chat_id, tg_user_id, true, None)
                .await;
            member.is_muted = false;
        }
        "kick" => {
            let _ = tg
                .ban_chat_member(group.tg_chat_id, tg_user_id, Some(now + 60))
                .await;
            let _ = tg.unban_chat_member(group.tg_chat_id, tg_user_id, true).await;
        }
        "ban" => {
            let _ = tg.ban_chat_member(group.tg_chat_id, tg_user_id, None).await;
            member.is_banned = true;
        }
        "unban" => {
            let _ = tg.unban_chat_member(group.tg_chat_id, tg_user_id, true).await;
            member.is_banned = false;
        }
        "whitelist" => {
            member.is_whitelisted = true;
        }
        "unwhitelist" => {
            member.is_whitelisted = false;
        }
        "reset_warns" => {
            member.warns_count = 0;
        }
        other => {
            return Err(AppError::BadRequest(format!("Unknown action: {other}")));
        }
    }

    member.updated_at = now;
    state.storage.update_member(&member).await?;

    let _ = state
        .storage
        .add_audit_log(&AuditLog {
            id: Uuid::new_v4().to_string(),
            user_id: Some(auth.0.sub),
            username: auth.0.username,
            action: format!("member.{}", req.action),
            target_type: "member".into(),
            target_id: format!("{group_id}:{tg_user_id}"),
            detail: format!("Executed {} on user {}", req.action, tg_user_id),
            created_at: now,
        })
        .await;

    Ok(Json(json!({ "ok": true, "member": member })))
}

#[derive(Deserialize)]
pub struct LedgerQuery {
    pub tg_user_id: Option<i64>,
    pub limit: Option<i64>,
}

pub async fn list_ledger(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
    Query(q): Query<LedgerQuery>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let entries = state
        .storage
        .list_points_ledger(&group_id, q.tg_user_id, q.limit.unwrap_or(100).min(500))
        .await?;
    Ok(Json(json!({ "ok": true, "ledger": entries })))
}

#[derive(Deserialize)]
pub struct InheritPointsReq {
    pub old_tg_user_id: i64,
    pub new_tg_user_id: i64,
    #[serde(default)]
    pub fee_percent: i64,
    pub request_id: String,
}

pub async fn inherit_points_api(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
    Json(req): Json<InheritPointsReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let (transferred, new_balance) = state.storage.transfer_points_atomic(
        &group_id,
        req.old_tg_user_id,
        req.new_tg_user_id,
        req.fee_percent,
        &auth.0.sub,
        &auth.0.username,
        &req.request_id,
        Utc::now().timestamp(),
    )
    .await?;
    Ok(Json(json!({
        "ok": true,
        "transferred": transferred,
        "new_balance": new_balance,
    })))
}
