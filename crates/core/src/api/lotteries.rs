use crate::api::middleware::{ensure_group_access, ensure_lottery_access, AuthUser};
use crate::engine::lottery::{
    cancel_lottery, draw_lottery, publish_lottery_to_group, refresh_lottery_card,
};
use crate::error::{AppError, AppResult};
use crate::models::{Lottery, LotteryConditions, LotteryPrize};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct LotteryQuery {
    pub group_id: Option<String>,
}

pub async fn list_lotteries(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<LotteryQuery>,
) -> AppResult<Json<Value>> {
    if let Some(gid) = q.group_id.as_deref() {
        let _ = ensure_group_access(&state, &auth, gid).await?;
    }
    let lotteries = state
        .storage
        .list_lotteries(q.group_id.as_deref(), auth.owner_scope())
        .await?;
    Ok(Json(json!({ "ok": true, "lotteries": lotteries })))
}

#[derive(Deserialize)]
pub struct PrizeInput {
    pub name: String,
    #[serde(default = "default_winners")]
    pub quantity: i64,
}

#[derive(Deserialize)]
pub struct CreateLotteryReq {
    pub group_id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub prize: String,
    #[serde(default = "default_winners")]
    pub winner_count: i64,
    #[serde(default)]
    pub cost_points: i64,
    #[serde(default)]
    pub min_points: i64,
    #[serde(default = "default_draw_type")]
    pub draw_type: String, // time | count | manual
    pub draw_at: Option<i64>,
    pub max_participants: Option<i64>,
    #[serde(default)]
    pub conditions: LotteryConditions,
    #[serde(default)]
    pub prizes: Vec<PrizeInput>,
}

fn default_winners() -> i64 {
    1
}
fn default_draw_type() -> String {
    "manual".into()
}

pub async fn create_lottery(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(mut req): Json<CreateLotteryReq>,
) -> AppResult<Json<Value>> {
    let (group, bot) = ensure_group_access(&state, &auth, &req.group_id).await?;
    req.conditions.join_command = crate::engine::lottery::validate_join_command(&state,&group,&req.conditions.join_command,None).await?;
    let now = Utc::now().timestamp();
    let lottery_id = Uuid::new_v4().to_string();

    let mut initial_prizes: Vec<LotteryPrize> = req
        .prizes
        .into_iter()
        .filter(|p| !p.name.trim().is_empty())
        .enumerate()
        .map(|(idx, p)| LotteryPrize {
            id: Uuid::new_v4().to_string(),
            lottery_id: lottery_id.clone(),
            name: p.name.trim().to_string(),
            quantity: p.quantity.max(1),
            sort_order: idx as i64,
            created_at: now,
        })
        .collect();

    if initial_prizes.is_empty() && !req.prize.trim().is_empty() {
        initial_prizes.push(LotteryPrize {
            id: Uuid::new_v4().to_string(),
            lottery_id: lottery_id.clone(),
            name: req.prize.trim().to_string(),
            quantity: req.winner_count.max(1),
            sort_order: 0,
            created_at: now,
        });
    }

    let total_winners: i64 = if initial_prizes.is_empty() {
        req.winner_count.max(1)
    } else {
        initial_prizes.iter().map(|p| p.quantity).sum()
    };
    let primary_prize = initial_prizes
        .first()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| req.prize.trim().to_string());

    let mut lottery = Lottery {
        id: lottery_id,
        bot_id: bot.id.clone(),
        group_id: group.id.clone(),
        tg_chat_id: group.tg_chat_id,
        tg_message_id: 0,
        title: req.title,
        description: req.description,
        prize: primary_prize,
        winner_count: total_winners,
        cost_points: req.cost_points.max(0),
        min_points: req.min_points.max(0),
        draw_type: req.draw_type,
        draw_at: req.draw_at,
        max_participants: req.max_participants,
        conditions: req.conditions,
        prizes: initial_prizes.clone(),
        status: "active".to_string(),
        created_by: auth.0.username.clone(),
        created_at: now,
        drawn_at: None,
        participant_count: 0,
    };

    state.storage.create_lottery(&lottery).await?;
    for p in &initial_prizes {
        state.storage.add_lottery_prize(p).await?;
    }

    let warning=publish_lottery_to_group(&state,&bot,&mut lottery).await.err().map(|e| {
        tracing::warn!(error=%e,"Failed to publish lottery message to Telegram group");
        "活动已创建，但群内卡片发送失败，请检查机器人权限；可配置口令供群友报名，或取消后重新创建。"
    });
    Ok(Json(json!({ "ok": true, "lottery": lottery,"warning":warning })))
}

#[derive(Deserialize)]
pub struct JoinCommandReq { pub join_command: String }

pub async fn update_join_command(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>, Json(req): Json<JoinCommandReq>) -> AppResult<Json<Value>> {
    let lottery=ensure_lottery_access(&state,&auth,&id).await?;
    if lottery.status!="active" { return Err(AppError::BadRequest("只能修改进行中的抽奖报名口令".into())); }
    let (group,_)=ensure_group_access(&state,&auth,&lottery.group_id).await?;
    let command=crate::engine::lottery::validate_join_command(&state,&group,&req.join_command,Some(&id)).await?;
    if !state.storage.set_lottery_join_command(&id,&command).await? { return Err(AppError::Conflict("抽奖状态已变更，请刷新后重试".into())); }
    // Update the existing announcement only; never send a new announcement.
    let warning=if lottery.tg_message_id<=0 {
        Some("口令已保存；此活动尚无群内卡片，请向群友说明报名口令与积分费用。")
    } else if lottery.conditions.join_command!=command {
        refresh_lottery_card(&state,&id).await.err().map(|_|"口令已保存，但群内卡片更新失败，群内旧提示可能过时。")
    } else { None };
    Ok(Json(json!({"ok":true,"join_command":command,"warning":warning})))
}

pub async fn add_prize(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(lottery_id): Path<String>,
    Json(req): Json<PrizeInput>,
) -> AppResult<Json<Value>> {
    let mut lottery = ensure_lottery_access(&state, &auth, &lottery_id).await?;
    if lottery.status != "active" {
        return Err(AppError::BadRequest("仅进行中的抽奖可新增奖品".into()));
    }
    if req.name.trim().is_empty() {
        return Err(AppError::BadRequest("奖品名称不能为空".into()));
    }

    let prize = LotteryPrize {
        id: Uuid::new_v4().to_string(),
        lottery_id: lottery.id.clone(),
        name: req.name.trim().to_string(),
        quantity: req.quantity.max(1),
        sort_order: lottery.prizes.len() as i64,
        created_at: Utc::now().timestamp(),
    };
    state.storage.add_lottery_prize(&prize).await?;

    let prizes = state.storage.list_lottery_prizes(&lottery.id).await?;
    lottery.winner_count = prizes.iter().map(|p| p.quantity).sum::<i64>().max(1);
    state.storage.update_lottery(&lottery).await?;
    let _ = refresh_lottery_card(&state, &lottery.id).await;

    Ok(Json(json!({ "ok": true, "prize": prize, "prizes": prizes })))
}

pub async fn delete_prize(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((lottery_id, prize_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let mut lottery = ensure_lottery_access(&state, &auth, &lottery_id).await?;
    if lottery.status != "active" {
        return Err(AppError::BadRequest("仅进行中的抽奖可删除奖品".into()));
    }
    if !state.storage.list_lottery_prizes(&lottery.id).await?.iter().any(|prize| prize.id == prize_id) {
        return Err(AppError::NotFound("奖品不存在".into()));
    }
    state.storage.delete_lottery_prize(&prize_id).await?;
    let prizes = state.storage.list_lottery_prizes(&lottery.id).await?;
    lottery.winner_count = prizes.iter().map(|p| p.quantity).sum::<i64>().max(1);
    state.storage.update_lottery(&lottery).await?;
    let _ = refresh_lottery_card(&state, &lottery.id).await;
    Ok(Json(json!({ "ok": true, "prizes": prizes })))
}

pub async fn list_lottery_entries(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_lottery_access(&state, &auth, &id).await?;
    let entries = state.storage.list_lottery_entries(&id).await?;
    Ok(Json(json!({ "ok": true, "entries": entries })))
}

pub async fn trigger_draw(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_lottery_access(&state, &auth, &id).await?;
    let winners = draw_lottery(&state, &id).await?;
    Ok(Json(json!({ "ok": true, "winners": winners })))
}

pub async fn trigger_cancel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = ensure_lottery_access(&state, &auth, &id).await?;
    cancel_lottery(&state, &id).await?;
    Ok(Json(json!({ "ok": true })))
}
