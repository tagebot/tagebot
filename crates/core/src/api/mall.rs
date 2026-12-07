use crate::api::middleware::{ensure_group_access, AuthUser};
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, MallCdKey, MallItem};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

pub async fn list_mall_items(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let items = state.storage.list_mall_items(&group_id, false).await?;
    Ok(Json(json!({ "ok": true, "items": items })))
}

#[derive(Deserialize)]
pub struct CreateMallItemReq {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub cost_points: i64,
    #[serde(default = "default_stock")]
    pub stock: i64, // -1 = unlimited
}

fn default_stock() -> i64 {
    -1
}

pub async fn create_mall_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
    Json(req): Json<CreateMallItemReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    if req.title.trim().is_empty() || req.cost_points < 0 {
        return Err(AppError::BadRequest("商品名称不能为空且积分不能为负".into()));
    }
    let now = Utc::now().timestamp();
    let item = MallItem {
        id: Uuid::new_v4().to_string(),
        group_id,
        title: req.title.trim().to_string(),
        description: req.description.trim().to_string(),
        cost_points: req.cost_points,
        stock: req.stock,
        is_active: true,
        created_at: now,
        updated_at: now,
    };
    state.storage.create_mall_item(&item).await?;
    Ok(Json(json!({ "ok": true, "item": item })))
}

#[derive(Deserialize)]
pub struct UpdateMallItemReq {
    pub title: Option<String>,
    pub description: Option<String>,
    pub cost_points: Option<i64>,
    pub stock: Option<i64>,
    pub is_active: Option<bool>,
}

pub async fn update_mall_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, item_id)): Path<(String, String)>,
    Json(req): Json<UpdateMallItemReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let mut item = state
        .storage
        .get_mall_item(&item_id)
        .await?
        .ok_or_else(|| AppError::NotFound("商品不存在".into()))?;
    if item.group_id != group_id {
        return Err(AppError::Forbidden("商品不属于该群组".into()));
    }
    let expected = item.clone();
    if let Some(t) = req.title {
        if !t.trim().is_empty() {
            item.title = t.trim().to_string();
        }
    }
    if let Some(d) = req.description {
        item.description = d.trim().to_string();
    }
    if let Some(c) = req.cost_points {
        item.cost_points = c.max(0);
    }
    if let Some(s) = req.stock {
        item.stock = s;
    }
    if let Some(a) = req.is_active {
        item.is_active = a;
    }
    item.updated_at = Utc::now().timestamp();
    state.storage.update_mall_item(&item, &expected).await?;
    Ok(Json(json!({ "ok": true, "item": item })))
}

pub async fn delete_mall_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, item_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let item = state.storage.get_mall_item(&item_id).await?
        .ok_or_else(|| AppError::NotFound("商品不存在".into()))?;
    if item.group_id != group_id {
        return Err(AppError::NotFound("商品不存在".into()));
    }
    state.storage.delete_mall_item(&item_id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn list_redemptions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let redemptions = state.storage.list_redemptions(&group_id, 100).await?;
    Ok(Json(json!({ "ok": true, "redemptions": redemptions })))
}

#[derive(Deserialize)]
pub struct UseCodeReq {
    pub code: String,
    #[serde(default)]
    pub group_id: Option<String>,
}

pub async fn use_redemption_code(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UseCodeReq>,
) -> AppResult<Json<Value>> {
    let code = req.code.trim().to_uppercase();
    let redemption = state
        .storage
        .get_redemption_by_code(&code)
        .await?
        .ok_or_else(|| AppError::NotFound("核销码不存在".into()))?;
    let _ = ensure_group_access(&state, &auth, &redemption.group_id).await?;
    if req.group_id.as_deref().is_some_and(|group_id| group_id != redemption.group_id) {
        return Err(AppError::BadRequest("核销码不属于当前管理群组".into()));
    }
    if redemption.status != "pending" {
        return Err(AppError::BadRequest(format!(
            "该核销码已被处理（状态：{}）",
            redemption.status
        )));
    }
    let now = Utc::now().timestamp();
    let used = state
        .storage
        .mark_mall_redemption_used_atomic(&redemption.id, &auth.0.username, now)
        .await?;
    if !used {
        return Err(AppError::Conflict("核销码已被处理".into()));
    }
    let _ = state
        .storage
        .add_audit_log(&AuditLog {
            id: Uuid::new_v4().to_string(),
            user_id: Some(auth.0.sub),
            username: auth.0.username,
            action: "mall.redeem_verify".into(),
            target_type: "redemption".into(),
            target_id: redemption.id.clone(),
            detail: format!("核销码 {} ({})", code, redemption.item_title),
            created_at: now,
        })
        .await;
    Ok(Json(json!({ "ok": true, "redemption": redemption })))
}

#[derive(Deserialize)]
pub struct ImportCdKeysReq {
    pub codes: Vec<String>,
}

pub async fn import_cdkeys(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((group_id, item_id)): Path<(String, String)>,
    Json(req): Json<ImportCdKeysReq>,
) -> AppResult<Json<Value>> {
    let _ = ensure_group_access(&state, &auth, &group_id).await?;
    let item = state.storage.get_mall_item(&item_id).await?
        .ok_or_else(|| AppError::NotFound("商品不存在".into()))?;
    if item.group_id != group_id {
        return Err(AppError::NotFound("商品不存在".into()));
    }
    let now = Utc::now().timestamp();
    let keys: Vec<MallCdKey> = req
        .codes
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|code| MallCdKey {
            id: Uuid::new_v4().to_string(),
            item_id: item_id.clone(),
            group_id: group_id.clone(),
            code,
            status: "available".into(),
            claimed_by_tg_id: None,
            claimed_at: None,
            created_at: now,
        })
        .collect();
    let added = state.storage.add_mall_cdkeys(&keys).await?;
    let available = state.storage.count_available_cdkeys(&item_id).await?;
    Ok(Json(json!({ "ok": true, "added": added, "available": available })))
}
