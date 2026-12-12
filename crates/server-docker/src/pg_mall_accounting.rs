//! Atomic PostgreSQL checkout. Telegram delivery is deliberately outside this transaction.

use sqlx::{postgres::PgRow, Row, PgPool};
use tagebot_core::crypto::random_hex_token;
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::models::{MallRedeemOutcome, MallRedemption};
use uuid::Uuid;

fn storage_error(error: sqlx::Error) -> AppError {
    AppError::Storage(error.to_string())
}

fn redemption_from_row(row: &PgRow) -> AppResult<MallRedemption> {
    Ok(MallRedemption {
        id: row.try_get("id").map_err(storage_error)?,
        item_id: row.try_get("item_id").map_err(storage_error)?,
        item_title: row.try_get("item_title").map_err(storage_error)?,
        group_id: row.try_get("group_id").map_err(storage_error)?,
        tg_user_id: row.try_get("tg_user_id").map_err(storage_error)?,
        display_name: row.try_get("display_name").map_err(storage_error)?,
        cost_points: row.try_get("cost_points").map_err(storage_error)?,
        redeem_code: row.try_get("redeem_code").map_err(storage_error)?,
        status: row.try_get("status").map_err(storage_error)?,
        used_by: row.try_get("used_by").map_err(storage_error)?,
        used_at: row.try_get("used_at").map_err(storage_error)?,
        created_at: row.try_get("created_at").map_err(storage_error)?,
    })
}

/// Recover only the requesting Telegram user's orders for the active bot.
pub(super) async fn list_user_redemptions(
    pool: &PgPool,
    bot_id: &str,
    tg_user_id: i64,
    limit: i64,
) -> AppResult<Vec<MallRedemption>> {
    let rows = sqlx::query(
        "SELECT r.* FROM mall_redemptions r JOIN groups g ON g.id = r.group_id \
         WHERE g.bot_id = $1 AND r.tg_user_id = $2 ORDER BY r.created_at DESC, r.id DESC LIMIT $3",
    )
    .bind(bot_id)
    .bind(tg_user_id)
    .bind(limit.clamp(1, 100))
    .fetch_all(pool)
    .await
    .map_err(storage_error)?;
    rows.iter().map(redemption_from_row).collect()
}

/// Failure keeps the order pending; a late failure must never undo a confirmed send.
pub(super) async fn mark_mall_delivery(
    pool: &PgPool,
    request_key: &str,
    delivered: bool,
    now: i64,
) -> AppResult<()> {
    let result = sqlx::query(
        "UPDATE mall_redemption_requests SET delivery_status = CASE \
         WHEN delivery_status = 'sent' OR $1 = 1 THEN 'sent' ELSE 'pending' END, \
         delivery_updated_at = $2 WHERE request_key = $3",
    )
    .bind(i64::from(delivered))
    .bind(now)
    .bind(request_key)
    .execute(pool)
    .await
    .map_err(storage_error)?;
    if result.rows_affected() != 1 {
        return Err(AppError::NotFound("Redemption request not found".into()));
    }
    Ok(())
}

/// Confirm only the listed orders that belong to this Telegram user and bot.
pub(super) async fn mark_user_redemptions_delivered(
    pool: &PgPool,
    bot_id: &str,
    tg_user_id: i64,
    redemption_ids: &[String],
    now: i64,
) -> AppResult<()> {
    if redemption_ids.is_empty() {
        return Ok(());
    }
    if redemption_ids.len() > 100 {
        return Err(AppError::BadRequest("Too many redemption IDs".into()));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(storage_error)?;
    for redemption_id in redemption_ids {
        sqlx::query(
            "UPDATE mall_redemption_requests SET delivery_status = 'sent', delivery_updated_at = $1 \
             WHERE redemption_id = $2 AND EXISTS (\
               SELECT 1 FROM mall_redemptions r JOIN groups g ON g.id = r.group_id \
               WHERE r.id = mall_redemption_requests.redemption_id AND r.tg_user_id = $3 AND g.bot_id = $4\
             )",
        )
        .bind(now)
        .bind(redemption_id)
        .bind(tg_user_id)
        .bind(bot_id)
        .execute(&mut *tx)
        .await
        .map_err(storage_error)?;
    }
    tx.commit().await.map_err(storage_error)?;
    Ok(())
}

/// A voucher can only transition from pending to used once.
pub(super) async fn mark_mall_redemption_used(
    pool: &PgPool,
    redemption_id: &str,
    operator: &str,
    now: i64,
) -> AppResult<bool> {
    let result = sqlx::query(
        "UPDATE mall_redemptions SET status = 'used', used_by = $1, used_at = $2 WHERE id = $3 AND status = 'pending'",
    )
    .bind(operator).bind(now).bind(redemption_id)
    .execute(pool).await.map_err(storage_error)?;
    Ok(result.rows_affected() == 1)
}

/// A request key must include the bot ID and the Telegram callback-query ID.
/// A replay returns the original checkout, even if the item is now sold out.
pub(super) async fn redeem_mall_atomic(
    pool: &PgPool,
    bot_id: &str,
    request_key: &str,
    item_id: &str,
    tg_user_id: i64,
    display_name: &str,
    now: i64,
) -> AppResult<MallRedeemOutcome> {
    if request_key.is_empty() {
        return Err(AppError::BadRequest(
            "Missing redemption request key".into(),
        ));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(storage_error)?;
    // Request IDs do not have a row until commit; guard retries before lookup.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("teleops:mall:{request_key}"))
        .execute(&mut *tx).await.map_err(storage_error)?;

    if let Some(row) = sqlx::query(
        "SELECT q.item_id AS request_item_id, q.tg_user_id AS request_user_id, g.bot_id AS request_bot_id, \
         q.balance_after, q.is_cdkey, r.* FROM mall_redemption_requests q \
         JOIN mall_redemptions r ON r.id = q.redemption_id \
         JOIN groups g ON g.id = r.group_id WHERE q.request_key = $1",
    )
    .bind(request_key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_error)?
    {
        let previous_item: String = row.try_get("request_item_id").map_err(storage_error)?;
        let previous_user: i64 = row.try_get("request_user_id").map_err(storage_error)?;
        let previous_bot: String = row.try_get("request_bot_id").map_err(storage_error)?;
        if previous_bot != bot_id {
            return Ok(MallRedeemOutcome::Unavailable);
        }
        if previous_item != item_id || previous_user != tg_user_id {
            return Err(AppError::Conflict(
                "Redemption request key already in use".into(),
            ));
        }
        let redemption = redemption_from_row(&row)?;
        let balance_after = row.try_get("balance_after").map_err(storage_error)?;
        let is_cdkey = row.try_get::<i64, _>("is_cdkey").map_err(storage_error)? != 0;
        tx.commit().await.map_err(storage_error)?;
        return Ok(MallRedeemOutcome::Success {
            redemption,
            balance_after,
            is_cdkey,
            replayed: true,
        });
    }

    let Some(item) = sqlx::query(
        "SELECT m.group_id, m.title, m.cost_points, m.stock, m.is_active \
         FROM mall_items m JOIN groups g ON g.id = m.group_id \
         WHERE m.id = $1 AND g.bot_id = $2 FOR UPDATE OF m",
    )
    .bind(item_id)
    .bind(bot_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_error)?
    else {
        return Ok(MallRedeemOutcome::Unavailable);
    };
    let group_id: String = item.try_get("group_id").map_err(storage_error)?;
    let title: String = item.try_get("title").map_err(storage_error)?;
    let cost: i64 = item.try_get("cost_points").map_err(storage_error)?;
    let stock: i64 = item.try_get("stock").map_err(storage_error)?;
    let active: i64 = item.try_get("is_active").map_err(storage_error)?;
    if active == 0 || stock == 0 || cost < 0 {
        return Ok(MallRedeemOutcome::Unavailable);
    }
    sqlx::query(
        "INSERT INTO group_members (id, group_id, tg_user_id, joined_at, updated_at) VALUES ($1, $2, $3, $4, $5) ON CONFLICT(group_id, tg_user_id) DO NOTHING",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&group_id)
    .bind(tg_user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(storage_error)?;
    // The balance must be locked before computing the resulting ledger entry.
    let balance = sqlx::query_scalar::<_, i64>(
        "SELECT points FROM group_members WHERE group_id = $1 AND tg_user_id = $2 FOR UPDATE",
    )
    .bind(&group_id).bind(tg_user_id)
    .fetch_one(&mut *tx).await.map_err(storage_error)?;
    if balance < cost {
        return Ok(MallRedeemOutcome::Insufficient { required: cost, balance });
    }
    let debit = sqlx::query(
        "UPDATE group_members SET points = points - $1, updated_at = $2 WHERE group_id = $3 AND tg_user_id = $4 AND points >= $5",
    )
    .bind(cost).bind(now).bind(&group_id).bind(tg_user_id).bind(cost)
    .execute(&mut *tx).await.map_err(storage_error)?;
    if debit.rows_affected() != 1 {
        return Err(AppError::Conflict("Balance changed during checkout".into()));
    }
    let reserved = sqlx::query(
        "UPDATE mall_items SET stock = CASE WHEN stock > 0 THEN stock - 1 ELSE stock END, updated_at = $1 WHERE id = $2 AND is_active = 1 AND stock != 0",
    )
    .bind(now).bind(item_id).execute(&mut *tx).await.map_err(storage_error)?;
    if reserved.rows_affected() != 1 {
        return Err(AppError::Conflict("Stock changed during checkout".into()));
    }

    let key = sqlx::query(
        "SELECT id, code FROM mall_cdkeys WHERE item_id = $1 AND group_id = $2 AND status = 'available' ORDER BY created_at, id LIMIT 1",
    )
    .bind(item_id).bind(&group_id).fetch_optional(&mut *tx).await.map_err(storage_error)?;
    let (code, is_cdkey) = if let Some(key) = key {
        let id: String = key.try_get("id").map_err(storage_error)?;
        let code: String = key.try_get("code").map_err(storage_error)?;
        let claimed = sqlx::query("UPDATE mall_cdkeys SET status = 'claimed', claimed_by_tg_id = $1, claimed_at = $2 WHERE id = $3 AND status = 'available'")
            .bind(tg_user_id).bind(now).bind(id).execute(&mut *tx).await.map_err(storage_error)?;
        if claimed.rows_affected() != 1 {
            return Err(AppError::Conflict(
                "Card key changed during checkout".into(),
            ));
        }
        (code, true)
    } else {
        (format!("EW-{}", random_hex_token(4).to_uppercase()), false)
    };
    let redemption = MallRedemption {
        id: Uuid::new_v4().to_string(),
        item_id: item_id.to_string(),
        item_title: title.clone(),
        group_id: group_id.clone(),
        tg_user_id,
        display_name: display_name.to_string(),
        cost_points: cost,
        redeem_code: code,
        status: if is_cdkey { "used" } else { "pending" }.into(),
        used_by: if is_cdkey { "AutoCDKey" } else { "" }.into(),
        used_at: if is_cdkey { Some(now) } else { None },
        created_at: now,
    };
    let balance_after = balance - cost;
    sqlx::query("INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES ($1, $2, $3, $4, $5, 'mall_redeem', $6, $7)")
        .bind(format!("mall:{request_key}")).bind(&group_id).bind(tg_user_id).bind(-cost)
        .bind(balance_after).bind(format!("积分商城兑换：{title}")).bind(now)
        .execute(&mut *tx).await.map_err(storage_error)?;
    sqlx::query("INSERT INTO mall_redemptions (id, item_id, item_title, group_id, tg_user_id, display_name, cost_points, redeem_code, status, used_by, used_at, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)")
        .bind(&redemption.id).bind(item_id).bind(&title).bind(&group_id).bind(tg_user_id)
        .bind(display_name).bind(cost).bind(&redemption.redeem_code).bind(&redemption.status)
        .bind(&redemption.used_by).bind(redemption.used_at).bind(now)
        .execute(&mut *tx).await.map_err(storage_error)?;
    sqlx::query("INSERT INTO mall_redemption_requests (request_key, item_id, tg_user_id, redemption_id, balance_after, is_cdkey, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7)")
        .bind(request_key).bind(item_id).bind(tg_user_id).bind(&redemption.id)
        .bind(balance_after).bind(if is_cdkey { 1_i64 } else { 0 }).bind(now)
        .execute(&mut *tx).await.map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Ok(MallRedeemOutcome::Success {
        redemption,
        balance_after,
        is_cdkey,
        replayed: false,
    })
}
