use crate::engine::engagement::process_red_packet_expire;
use crate::engine::lottery::draw_lottery;
use crate::engine::verify::process_verify_timeout;
use crate::error::{AppError, AppResult};
use crate::models::{BotRecord, ScheduledJob};
use crate::state::AppState;
use crate::telegram::Message;
use chrono::Utc;
use serde_json::{json, Value};
use uuid::Uuid;

/// Queue deletion of the user's original group command, without retaining its text.
/// Ephemeral message IDs may be reused after expiry, so a delayed deletion of
/// one could remove a different message. Telegram already hides those commands.
pub async fn schedule_command_deletion(state: &AppState, bot: &BotRecord, msg: &Message) -> AppResult<()> {
    schedule_message_deletion(state,&bot.id,msg).await
}

/// Ordinary Telegram message IDs are stable within their chat. Temporary
/// message IDs are deliberately excluded because Telegram may reuse them.
pub async fn schedule_message_deletion(state: &AppState, bot_id: &str, msg: &Message) -> AppResult<()> {
    if msg.message_id <= 0 { return Ok(()); }
    let now = Utc::now().timestamp();
    state.storage.enqueue_job(&ScheduledJob {
        id: Uuid::new_v4().to_string(),
        job_type: "delete_command".into(),
        payload_json: json!({"bot_id":bot_id,"chat_id":msg.chat.id,"message_id":msg.message_id}).to_string(),
        run_at: now + 30,
        status: "pending".into(), last_error: None, created_at: now,
    }).await
}

/// Process all due scheduled jobs. Called by Tokio interval in Docker,
/// and by `#[event(scheduled)]` Cron Trigger in Cloudflare Workers.
pub async fn run_due_jobs(state: &AppState) -> AppResult<usize> {
    let now = Utc::now().timestamp();
    let jobs = state.storage.list_due_jobs(now, 50).await?;
    let mut processed = 0;

    for job in jobs {
        let payload: Value = serde_json::from_str(&job.payload_json).unwrap_or(Value::Null);
        let res = match job.job_type.as_str() {
            "verify_timeout" => {
                if let Some(vid) = payload.get("verification_id").and_then(|v| v.as_str()) {
                    process_verify_timeout(state, vid).await
                } else {
                    Ok(())
                }
            }
            "lottery_draw" => {
                if let Some(lid) = payload.get("lottery_id").and_then(|v| v.as_str()) {
                    draw_lottery(state, lid).await.map(|_| ())
                } else {
                    Ok(())
                }
            }
            "red_packet_expire" => {
                if let Some(pid) = payload.get("packet_id").and_then(|v| v.as_str()) {
                    process_red_packet_expire(state, pid).await
                } else {
                    Ok(())
                }
            }
            "delete_message" => {
                if let (Some(bot_id), Some(chat_id), Some(msg_id)) = (
                    payload.get("bot_id").and_then(|v| v.as_str()),
                    payload.get("chat_id").and_then(|v| v.as_i64()),
                    payload.get("message_id").and_then(|v| v.as_i64()),
                ) {
                    if let Some(bot) = state.storage.get_bot(bot_id).await? {
                        if let Ok(tg) = state.tg_client(&bot) {
                            let _ = tg.delete_message(chat_id, msg_id).await;
                        }
                    }
                }
                Ok(())
            }
            "delete_command" => {
                if let (Some(bot_id), Some(chat_id), Some(msg_id)) = (
                    payload.get("bot_id").and_then(Value::as_str),
                    payload.get("chat_id").and_then(Value::as_i64),
                    payload.get("message_id").and_then(Value::as_i64).filter(|id| *id > 0),
                ) {
                    if let Some(bot) = state.storage.get_bot(bot_id).await? {
                        let client=state.tg_client(&bot);
                        let deleted=match client {Ok(tg)=>tg.delete_message(chat_id,msg_id).await,Err(error)=>Err(error)};
                        match deleted {
                            Ok(true) => Ok(()),
                            Ok(false) => Err(AppError::Telegram("Telegram did not delete the command".into())),
                            Err(e) if e.to_string().to_ascii_lowercase().contains("message to delete not found") => Ok(()),
                            Err(e) => Err(e),
                        }
                    } else { Ok(()) }
                } else { Ok(()) }
            }
            _ => Ok(()),
        };

        match res {
            Ok(_) => {
                let _ = state.storage.mark_job_done(&job.id).await;
            }
            Err(e) => {
                tracing::warn!(job_id = %job.id, job_type = %job.job_type, error = %e, "Scheduled job failed");
                if job.job_type == "red_packet_expire" || (job.job_type == "delete_command" && now - job.created_at < 300) {
                    // Retry temporary failures; command cleanup stops after five minutes.
                    state.storage.retry_job(&job.id, Utc::now().timestamp() + 60, &e.to_string()).await?;
                } else {
                    state.storage.mark_job_failed(&job.id, &e.to_string()).await?;
                }
            }
        }
        processed += 1;
    }

    processed += crate::engine::service_feedback::process_due_cases(state).await?;

    Ok(processed)
}

/// Slow Telegram tag I/O is isolated from the critical scheduled-job loop.
pub async fn run_due_level_jobs(state: &AppState) -> AppResult<()> {
    for job in state.storage.due_level_sync_jobs(Utc::now().timestamp()).await? {
        let payload: Value = serde_json::from_str(&job.payload_json).unwrap_or(Value::Null);
        if let Err(e) = crate::engine::levels::run_batch(state, &payload).await {
            state.storage.retry_job(&job.id, Utc::now().timestamp()+300, &e.to_string()).await?;
            tracing::warn!(job_id=%job.id,error=%e,"Level tag sync deferred");
        }
    }
    Ok(())
}
