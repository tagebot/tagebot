use crate::engine::process_update;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::telegram::Update;
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use serde_json::{json, Value};

pub async fn telegram_webhook(
    State(state): State<AppState>,
    Path(bot_id): Path<String>,
    headers: HeaderMap,
    Json(update): Json<Update>,
) -> AppResult<Json<Value>> {
    let bot = state
        .storage
        .get_bot(&bot_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Bot not found".into()))?;

    if !bot.is_active {
        return Ok(Json(json!({ "ok": true, "ignored": "bot_inactive" })));
    }

    let provided_secret = headers
        .get("x-telegram-bot-api-secret-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if provided_secret != bot.webhook_secret {
        return Err(AppError::Unauthorized("Invalid webhook secret".into()));
    }

    if let Err(e) = process_update(&state, &bot, update).await {
        tracing::error!(bot_id = %bot.id, error = %e, "Failed to process webhook update");
    }

    Ok(Json(json!({ "ok": true })))
}
