//! Transaction boundaries for red-packet accounting on PostgreSQL.
//!
//! All balance, ledger, packet and expiry-job changes commit together. External
//! Telegram calls must happen after these functions return successfully.

use sqlx::{postgres::PgRow, Row, Postgres, PgPool, Transaction};
use teleops_core::error::{AppError, AppResult};
use teleops_core::models::{RedPacket, RedPacketClaim};
use uuid::Uuid;

fn storage_error(err: sqlx::Error) -> AppError {
    AppError::Storage(err.to_string())
}

fn packet_from_row(r: &PgRow) -> RedPacket {
    RedPacket {
        id: r.get("id"),
        bot_id: r.get("bot_id"),
        group_id: r.get("group_id"),
        tg_chat_id: r.get("tg_chat_id"),
        tg_message_id: r.get("tg_message_id"),
        creator_tg_id: r.get("creator_tg_id"),
        creator_name: r.get("creator_name"),
        packet_type: r.get("packet_type"),
        password: r.get("password"),
        total_points: r.get("total_points"),
        remaining_points: r.get("remaining_points"),
        total_count: r.get("total_count"),
        remaining_count: r.get("remaining_count"),
        expires_at: r.get("expires_at"),
        status: r.get("status"),
        created_at: r.get("created_at"),
    }
}

async fn current_packet(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
) -> AppResult<Option<RedPacket>> {
    let row = sqlx::query("SELECT * FROM red_packets WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage_error)?;
    Ok(row.as_ref().map(packet_from_row))
}

async fn change_balance(
    tx: &mut Transaction<'_, Postgres>,
    group_id: &str,
    user_id: i64,
    delta: i64,
    source: &str,
    remark: &str,
    ledger_id: &str,
    now: i64,
) -> AppResult<i64> {
    if delta > 0 {
        // Users can click a packet before sending a message in the group.
        // Insert only a zero-balance member; never overwrite an existing row.
        sqlx::query("INSERT INTO group_members (id, group_id, tg_user_id, joined_at, updated_at) VALUES ($1, $2, $3, $4, $5) ON CONFLICT(group_id, tg_user_id) DO NOTHING")
            .bind(Uuid::new_v4().to_string()).bind(group_id).bind(user_id).bind(now).bind(now)
            .execute(&mut **tx).await.map_err(storage_error)?;
    }
    let balance: Option<i64> = if delta < 0 {
        let debit = delta
            .checked_neg()
            .ok_or_else(|| AppError::BadRequest("积分金额无效".into()))?;
        sqlx::query_scalar("UPDATE group_members SET points=points-$1, updated_at=$2 WHERE group_id=$3 AND tg_user_id=$4 AND points>=$5 RETURNING points")
            .bind(debit).bind(now).bind(group_id).bind(user_id).bind(debit)
            .fetch_optional(&mut **tx).await.map_err(storage_error)?
    } else {
        let max_before = i64::MAX
            .checked_sub(delta)
            .ok_or_else(|| AppError::BadRequest("积分金额无效".into()))?;
        sqlx::query_scalar("UPDATE group_members SET points=points+$1, updated_at=$2 WHERE group_id=$3 AND tg_user_id=$4 AND points>=0 AND points<=$5 RETURNING points")
            .bind(delta).bind(now).bind(group_id).bind(user_id).bind(max_before)
            .fetch_optional(&mut **tx).await.map_err(storage_error)?
    };
    let balance = balance.ok_or_else(|| {
        if delta < 0 {
            AppError::BadRequest("积分不足".into())
        } else {
            AppError::Conflict("积分余额无效或超出允许范围".into())
        }
    })?;
    sqlx::query("INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(ledger_id).bind(group_id).bind(user_id).bind(delta).bind(balance).bind(source).bind(remark).bind(now)
        .execute(&mut **tx).await.map_err(storage_error)?;
    Ok(balance)
}

/// `packet.id` must be stable for retries of the same source message.
/// Returns false when that exact packet was already created.
pub(super) async fn create_packet(pool: &PgPool, packet: &RedPacket) -> AppResult<bool> {
    if packet.id.is_empty()
        || packet.tg_message_id != 0
        || packet.total_points < 1
        || packet.total_count < 1
        || packet.total_count > 100
        || packet.total_points < packet.total_count
        || packet.remaining_points != packet.total_points
        || packet.remaining_count != packet.total_count
        || packet.status != "active"
        || packet.expires_at <= packet.created_at
    {
        return Err(AppError::BadRequest("红包参数无效".into()));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(storage_error)?;
    // An absent packet cannot be row-locked. Serialize even concurrent first
    // submissions with the same request ID before reading or debiting.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("teleops:red-packet:{}", packet.id))
        .execute(&mut *tx).await.map_err(storage_error)?;
    if let Some(existing) = current_packet(&mut tx, &packet.id).await? {
        if existing.bot_id != packet.bot_id
            || existing.group_id != packet.group_id
            || existing.tg_chat_id != packet.tg_chat_id
            || existing.creator_tg_id != packet.creator_tg_id
            || existing.total_points != packet.total_points
            || existing.total_count != packet.total_count
            || existing.packet_type != packet.packet_type
            || existing.password != packet.password
        {
            return Err(AppError::Conflict("红包请求标识已被其他操作使用".into()));
        }
        tx.commit().await.map_err(storage_error)?;
        return Ok(false);
    }
    change_balance(
        &mut tx,
        &packet.group_id,
        packet.creator_tg_id,
        -packet.total_points,
        "red_packet_send",
        "发送积分红包",
        &format!("red-packet:{}:send", packet.id),
        packet.created_at,
    )
    .await?;
    sqlx::query("INSERT INTO red_packets (id, bot_id, group_id, tg_chat_id, tg_message_id, creator_tg_id, creator_name, packet_type, password, total_points, remaining_points, total_count, remaining_count, expires_at, status, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)")
        .bind(&packet.id).bind(&packet.bot_id).bind(&packet.group_id).bind(packet.tg_chat_id).bind(packet.tg_message_id)
        .bind(packet.creator_tg_id).bind(&packet.creator_name).bind(&packet.packet_type).bind(&packet.password)
        .bind(packet.total_points).bind(packet.remaining_points).bind(packet.total_count).bind(packet.remaining_count)
        .bind(packet.expires_at).bind(&packet.status).bind(packet.created_at)
        .execute(&mut *tx).await.map_err(storage_error)?;
    let job_payload = serde_json::json!({ "packet_id": packet.id }).to_string();
    sqlx::query("INSERT INTO scheduled_jobs (id, job_type, payload_json, run_at, status, created_at) VALUES ($1, 'red_packet_expire', $2, $3, 'pending', $4)")
        .bind(format!("red-packet-expire:{}", packet.id)).bind(job_payload).bind(packet.expires_at).bind(packet.created_at)
        .execute(&mut *tx).await.map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Ok(true)
}

/// Returns (updated packet, actual claim amount, claimant balance), or None
/// if the packet is unavailable or this user has already claimed it.
pub(super) async fn claim_packet(
    pool: &PgPool,
    packet_id: &str,
    claim: &RedPacketClaim,
) -> AppResult<Option<(RedPacket, i64, i64)>> {
    if claim.packet_id != packet_id || claim.amount <= 0 {
        return Err(AppError::BadRequest("红包领取参数无效".into()));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(storage_error)?;
    let Some(mut packet) = current_packet(&mut tx, packet_id).await? else {
        return Ok(None);
    };
    if packet.status != "active"
        || packet.remaining_count <= 0
        || claim.created_at >= packet.expires_at
    {
        return Ok(None);
    }
    if packet.remaining_points < packet.remaining_count {
        return Err(AppError::Conflict("红包剩余金额异常，需要人工对账".into()));
    }
    let previous: Option<i64> =
        sqlx::query_scalar("SELECT 1::bigint FROM red_packet_claims WHERE packet_id=$1 AND tg_user_id=$2")
            .bind(packet_id)
            .bind(claim.tg_user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage_error)?;
    if previous.is_some() {
        return Ok(None);
    }
    let amount = if packet.remaining_count == 1 {
        packet.remaining_points
    } else if packet.packet_type == "equal" {
        packet.remaining_points / packet.remaining_count
    } else {
        claim
            .amount
            .min(packet.remaining_points - (packet.remaining_count - 1))
    };
    sqlx::query("INSERT INTO red_packet_claims (id, packet_id, tg_user_id, display_name, amount, created_at) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(&claim.id).bind(packet_id).bind(claim.tg_user_id).bind(&claim.display_name).bind(amount).bind(claim.created_at)
        .execute(&mut *tx).await.map_err(storage_error)?;
    packet.remaining_points -= amount;
    packet.remaining_count -= 1;
    if packet.remaining_count == 0 {
        packet.status = "finished".into();
    }
    sqlx::query(
        "UPDATE red_packets SET remaining_points=$1, remaining_count=$2, status=$3 WHERE id=$4",
    )
    .bind(packet.remaining_points)
    .bind(packet.remaining_count)
    .bind(&packet.status)
    .bind(packet_id)
    .execute(&mut *tx)
    .await
    .map_err(storage_error)?;
    let balance = change_balance(
        &mut tx,
        &packet.group_id,
        claim.tg_user_id,
        amount,
        "red_packet_claim",
        &format!("领取 {} 的积分红包", packet.creator_name),
        &format!("red-packet:{packet_id}:claim:{}", claim.tg_user_id),
        claim.created_at,
    )
    .await?;
    tx.commit().await.map_err(storage_error)?;
    Ok(Some((packet, amount, balance)))
}

/// Returns the newly expired packet and its refunded amount, once only.
pub(super) async fn expire_packet(
    pool: &PgPool,
    packet_id: &str,
    now: i64,
) -> AppResult<Option<(RedPacket, i64)>> {
    finish_packet(pool, packet_id, now, false).await
}

/// Immediately refunds an unpublished packet after Telegram send fails.
/// A published message can never be cancelled by this recovery path.
pub(super) async fn cancel_unpublished_packet(
    pool: &PgPool,
    packet_id: &str,
    now: i64,
) -> AppResult<Option<(RedPacket, i64)>> {
    finish_packet(pool, packet_id, now, true).await
}

async fn finish_packet(
    pool: &PgPool,
    packet_id: &str,
    now: i64,
    cancel_unpublished: bool,
) -> AppResult<Option<(RedPacket, i64)>> {
    let mut tx = pool
        .begin()
        .await
        .map_err(storage_error)?;
    let Some(mut packet) = current_packet(&mut tx, packet_id).await? else {
        return Ok(None);
    };
    if packet.status != "active"
        || (cancel_unpublished && packet.tg_message_id != 0)
        || (!cancel_unpublished && packet.expires_at > now)
    {
        return Ok(None);
    }
    if packet.remaining_points < 0 || packet.remaining_count < 0 {
        return Err(AppError::Conflict("红包剩余金额异常，需要人工对账".into()));
    }
    let refund = packet.remaining_points;
    packet.status = "expired".into();
    packet.remaining_points = 0;
    packet.remaining_count = 0;
    sqlx::query(
        "UPDATE red_packets SET remaining_points=0, remaining_count=0, status='expired' WHERE id=$1",
    )
    .bind(packet_id)
    .execute(&mut *tx)
    .await
    .map_err(storage_error)?;
    if refund > 0 {
        change_balance(
            &mut tx,
            &packet.group_id,
            packet.creator_tg_id,
            refund,
            "red_packet_refund",
            "积分红包过期未领完自动退回",
            &format!("red-packet:{packet_id}:refund"),
            now,
        )
        .await?;
    }
    tx.commit().await.map_err(storage_error)?;
    Ok(Some((packet, refund)))
}
