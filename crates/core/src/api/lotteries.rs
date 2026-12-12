use crate::api::middleware::{ensure_group_access, ensure_lottery_access, AuthUser};
use crate::engine::lottery::{
    cancel_lottery, draw_lottery, publish_lottery_to_group, refresh_lottery_card,
};
use crate::error::{AppError, AppResult};
use crate::models::{AuditLog, BotRecord, GroupRecord, Lottery, LotteryConditions, LotteryPrize};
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
    let target = if let Some(gid) = q.group_id.as_deref() {
        Some(ensure_group_access(&state, &auth, gid).await?.0)
    } else { None };
    let mut lotteries = state
        .storage
        .list_lotteries(q.group_id.as_deref(), auth.owner_scope())
        .await?;
    if let Some(group) = target {
        lotteries.retain(|lottery| lottery.group_id == group.id && lottery.bot_id == group.bot_id);
    }
    if !auth.is_super_admin() {
        let groups = state.storage.list_groups(None, auth.owner_scope()).await?;
        let visible: std::collections::HashSet<String> = groups.into_iter().filter(|g| !g.settings.removed_from_management).map(|g| g.id).collect();
        lotteries.retain(|lottery| visible.contains(&lottery.group_id));
    }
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
    if !group.is_active || !bot.is_active || !matches!(group.chat_type.as_str(), "group" | "supergroup") {
        return Err(AppError::BadRequest("请选择机器人仍在其中且已启用的普通群或超级群".into()));
    }
    let command_lock = crate::engine::lottery::acquire_command_config_lock(&group.id)?;
    req.conditions.join_command = crate::engine::lottery::validate_join_command(&state,&group,&req.conditions.join_command,None).await?;
    validate_announcement_template(&req.conditions)?;
    let (mut lottery, initial_prizes) = prepare_lottery(req, &group, &bot, &auth.0.username);
    validate_lottery_card(&lottery, &group)?;
    validate_lottery_draw_announcement(&lottery, &group)?;

    state.storage.create_lottery(&lottery).await?;
    drop(command_lock);
    for p in &initial_prizes {
        state.storage.add_lottery_prize(p).await?;
    }

    let warning = match publish_lottery_to_group(&state, &bot, &mut lottery).await {
        Ok(warning) => warning,
        Err(error) => {
            tracing::warn!(error=%error, group_id=%group.id, lottery_id=%lottery.id,"Failed to publish lottery message to Telegram group");
            Some(match error {
                AppError::Telegram(reason) => format!("群内活动卡片发布失败：{reason}"),
                AppError::Conflict(reason) | AppError::BadRequest(reason) | AppError::NotFound(reason) => reason,
                _ => "活动已创建，但发送状态或开奖任务更新失败，请查看服务端日志。".to_string(),
            })
        }
    };
    Ok(Json(json!({ "ok": true, "lottery": lottery,"warning":warning })))
}

fn validate_announcement_template(conditions: &LotteryConditions) -> AppResult<()> {
    if conditions.announcement_template.chars().count() > 3000 {
        return Err(AppError::BadRequest("活动消息模板最多 3000 个字符".into()));
    }
    if conditions.draw_announcement_template.chars().count() > 3000 {
        return Err(AppError::BadRequest("开奖后消息模板最多 3000 个字符".into()));
    }
    if conditions.silent_blacklist_user_ids.chars().count() > 10_000 {
        return Err(AppError::BadRequest("本场静默黑名单最多 10000 个字符".into()));
    }
    let blacklist_ids: Vec<&str> = conditions.silent_blacklist_user_ids
        .split(|c| matches!(c, ',' | '，' | ';' | '；' | '\n' | ' ' | '\t'))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect();
    if blacklist_ids.len() > 500 || blacklist_ids.iter().any(|value| value.parse::<i64>().map_or(true, |id| id <= 0)) {
        return Err(AppError::BadRequest("本场静默黑名单只接受最多 500 个正数 Telegram User ID".into()));
    }
    Ok(())
}

fn validate_lottery_card(lottery: &Lottery, group: &GroupRecord) -> AppResult<()> {
    let (text, _) = crate::engine::lottery::format_lottery_card(
        lottery, &group.settings.lottery, 0,
    );
    if text.chars().count() > 4096 {
        return Err(AppError::BadRequest("活动消息渲染后超过 Telegram 4096 字符限制，请缩短模板、奖品或活动说明".into()));
    }
    Ok(())
}

fn validate_lottery_draw_announcement(lottery: &Lottery, group: &GroupRecord) -> AppResult<()> {
    let preview = crate::engine::lottery::format_lottery_draw_preview(lottery, &group.settings.lottery);
    if preview.chars().count() > 4096 {
        return Err(AppError::BadRequest("开奖公告预览渲染后超过 Telegram 4096 字符限制，请缩短模板或奖品名称".into()));
    }
    Ok(())
}

/// Both preview and publication use the same activity and card construction.
fn prepare_lottery(req: CreateLotteryReq, group: &GroupRecord, bot: &BotRecord, username: &str) -> (Lottery, Vec<LotteryPrize>) {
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

    let lottery = Lottery {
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
        created_by: username.to_string(),
        created_at: now,
        drawn_at: None,
        participant_count: 0,
    };

    (lottery, initial_prizes)
}

#[derive(Deserialize)]
pub struct PreviewLotteryReq {
    /// Deprecated manual recipient for older clients. New clients omit this and
    /// previews are sent to the current group owner resolved from Telegram.
    #[serde(default)]
    pub admin_tg_user_id: String,
    #[serde(flatten)]
    pub lottery: CreateLotteryReq,
}

pub async fn preview_lottery(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(mut req): Json<PreviewLotteryReq>,
) -> AppResult<Json<Value>> {
    let (group, bot) = ensure_group_access(&state, &auth, &req.lottery.group_id).await?;
    if !group.is_active || !bot.is_active || !matches!(group.chat_type.as_str(), "group" | "supergroup") {
        return Err(AppError::BadRequest("请选择机器人仍在其中的群组".into()));
    }
    let requested_admin_id = req.admin_tg_user_id.trim().parse::<i64>().ok().filter(|id| *id > 0);
    req.lottery.conditions.join_command = crate::engine::lottery::validate_join_command(
        &state, &group, &req.lottery.conditions.join_command, None,
    ).await?;
    validate_announcement_template(&req.lottery.conditions)?;
    let (lottery, _) = prepare_lottery(req.lottery, &group, &bot, &auth.0.username);
    validate_lottery_card(&lottery, &group)?;
    validate_lottery_draw_announcement(&lottery, &group)?;
    let cfg = group.settings.lottery.clone();
    let tg = state.tg_client(&bot)?;
    let recipient = if let Some(admin_id) = requested_admin_id {
        // Compatibility path for existing API clients. The web UI always uses
        // the live group owner path below and no longer asks for a numeric ID.
        let admin = tg.get_chat_member(group.tg_chat_id, admin_id).await
            .map_err(|error| AppError::Telegram(format!("无法核实接收人的群管理员身份：{error}")))?;
        if admin.user.id != admin_id || admin.user.is_bot || !matches!(admin.status.as_str(), "creator" | "administrator") {
            return Err(AppError::Forbidden("接收人必须是目标群的真人管理员".into()));
        }
        admin.user
    } else {
        let admins = tg.get_chat_administrators(group.tg_chat_id).await
            .map_err(|error| AppError::Telegram(format!("无法读取目标群当前群主：{error}")))?;
        admins.into_iter().find(|member| member.status == "creator" && !member.user.is_bot)
            .ok_or_else(|| AppError::Telegram("Telegram 未返回该群的真人群主信息，请确认机器人仍在群内".into()))?.user
    };
    let (card, mut keyboard) = crate::engine::lottery::format_lottery_card(&lottery, &cfg, 0);
    for row in &mut keyboard.inline_keyboard {
        for button in row { button.callback_data = Some("lottery:preview".into()); }
    }
    let text = format!("<b>🔎 活动预览（不会创建活动或扣分）</b>\n\n{card}");
    tg.send_message(recipient.id, &text, Some("HTML"), Some(keyboard), None, None).await
        .map_err(|error| {
            tracing::warn!(error=%error, "Lottery preview could not be delivered");
            match error {
                AppError::Telegram(reason) => AppError::Telegram(format!("私聊预览发送失败：{reason}")),
                _ => AppError::Telegram("私聊预览发送失败，请检查接收人是否已向机器人发送 /start，并查看服务端日志".into()),
            }
        })?;
    let draw_preview = crate::engine::lottery::format_lottery_draw_preview(&lottery, &cfg);
    tg.send_message(recipient.id, &draw_preview, Some("HTML"), None, None, None).await
        .map_err(|error| match error {
            AppError::Telegram(reason) => AppError::Telegram(format!("活动卡片预览已发送，但开奖公告预览发送失败：{reason}")),
            _ => AppError::Telegram("活动卡片预览已发送，但开奖公告预览发送失败".into()),
        })?;
    Ok(Json(json!({"ok": true, "recipient": {
        "id": recipient.id,
        "name": recipient.display_name(),
        "username": recipient.username,
    }})))
}

pub async fn republish_lottery(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let lottery = ensure_lottery_access(&state, &auth, &id).await?;
    if lottery.status != "active" {
        return Err(AppError::BadRequest("只能发布进行中的抽奖活动".into()));
    }
    if lottery.tg_message_id > 0 {
        return Err(AppError::Conflict("该活动已有群内消息，请刷新活动列表后重试".into()));
    }
    let _lock = crate::engine::lottery::acquire_command_config_lock(&lottery.group_id)?;
    let Some(mut current) = state.storage.get_lottery(&id).await? else {
        return Err(AppError::NotFound("抽奖活动不存在".into()));
    };
    if current.status != "active" || current.tg_message_id > 0 {
        return Err(AppError::Conflict("活动状态已变化，请刷新后重试".into()));
    }
    let (group, bot) = ensure_group_access(&state, &auth, &current.group_id).await?;
    if bot.id != current.bot_id || !group.is_active || !bot.is_active || !matches!(group.chat_type.as_str(), "group" | "supergroup") {
        return Err(AppError::BadRequest("机器人当前未加入或未启用目标群组".into()));
    }
    validate_lottery_card(&current, &group)?;
    validate_lottery_draw_announcement(&current, &group)?;
    let warning = publish_lottery_to_group(&state, &bot, &mut current).await?;
    Ok(Json(json!({"ok":true,"lottery":current,"warning":warning})))
}

#[derive(Deserialize)]
pub struct JoinCommandReq { pub join_command: String }

pub async fn update_join_command(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>, Json(req): Json<JoinCommandReq>) -> AppResult<Json<Value>> {
    let lottery=ensure_lottery_access(&state,&auth,&id).await?;
    if lottery.status!="active" { return Err(AppError::BadRequest("只能修改进行中的抽奖报名口令".into())); }
    let (group,_)=ensure_group_access(&state,&auth,&lottery.group_id).await?;
    let command_lock=crate::engine::lottery::acquire_command_config_lock(&group.id)?;
    let command=crate::engine::lottery::validate_join_command(&state,&group,&req.join_command,Some(&id)).await?;
    if !state.storage.set_lottery_join_command(&id,&command).await? { return Err(AppError::Conflict("抽奖状态已变更，请刷新后重试".into())); }
    drop(command_lock);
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

pub async fn delete_lottery_record(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    auth.require_super_admin()?;
    let lottery = state.storage.get_lottery(&id).await?
        .ok_or_else(|| AppError::NotFound("抽奖记录不存在".into()))?;
    if lottery.status == "active" {
        return Err(AppError::BadRequest("进行中的活动不能直接删除；请先结束或取消活动，再删除记录".into()));
    }
    if !state.storage.delete_lottery_if_inactive(&id).await? {
        return Err(AppError::Conflict("活动状态已变化，请刷新列表后重试".into()));
    }
    let _ = state.storage.add_audit_log(&AuditLog {
        id: Uuid::new_v4().to_string(),
        user_id: Some(auth.0.sub),
        username: auth.0.username,
        action: "lottery.delete".into(),
        target_type: "lottery".into(),
        target_id: id,
        detail: "删除已结束的抽奖记录；未修改积分余额或积分流水".into(),
        created_at: Utc::now().timestamp(),
    }).await;
    Ok(Json(json!({"ok":true,"financial_data_changed":false})))
}
