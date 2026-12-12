//! Atomic balance, statistics and audit transfer with durable retry keys.

use sqlx::{Row, PgPool};
use tagebot_core::error::{AppError, AppResult};
use uuid::Uuid;

fn storage_error(err: sqlx::Error) -> AppError {
    AppError::Storage(err.to_string())
}

/// The caller must reuse the same unpredictable `request_id` for every retry
/// of an operation, including after timeouts and page reloads.
pub(super) async fn transfer_points(
    pool: &PgPool,
    group_id: &str,
    old_id: i64,
    new_id: i64,
    fee_percent: i64,
    operator_id: &str,
    operator: &str,
    request_id: &str,
    now: i64,
) -> AppResult<(i64, i64)> {
    if old_id == new_id {
        return Err(AppError::BadRequest("原账号与目标账号不能相同".into()));
    }
    if group_id.is_empty()
        || operator_id.is_empty()
        || request_id.is_empty()
        || request_id.len() > 128
        || !request_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        || !(0..=100).contains(&fee_percent)
    {
        return Err(AppError::BadRequest("积分继承参数或请求标识无效".into()));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(storage_error)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("teleops:points-transfer:{request_id}"))
        .execute(&mut *tx).await.map_err(storage_error)?;
    if let Some(previous) = sqlx::query("SELECT group_id, old_tg_user_id, new_tg_user_id, fee_percent, operator_id, transferred, new_balance FROM points_transfers WHERE request_id=$1")
        .bind(request_id).fetch_optional(&mut *tx).await.map_err(storage_error)?
    {
        if previous.get::<String, _>("group_id") != group_id
            || previous.get::<i64, _>("old_tg_user_id") != old_id
            || previous.get::<i64, _>("new_tg_user_id") != new_id
            || previous.get::<i64, _>("fee_percent") != fee_percent
            || previous.get::<String, _>("operator_id") != operator_id
        {
            return Err(AppError::Conflict("积分继承请求标识已用于其他操作".into()));
        }
        let result = (previous.get("transferred"), previous.get("new_balance"));
        tx.commit().await.map_err(storage_error)?;
        return Ok(result);
    }

    // Establish the destination before acquiring row locks, then lock both
    // members in a deterministic order so reciprocal transfers cannot deadlock.
    let source_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM group_members WHERE group_id=$1 AND tg_user_id=$2)")
        .bind(group_id).bind(old_id).fetch_one(&mut *tx).await.map_err(storage_error)?;
    if !source_exists { return Err(AppError::NotFound("未找到原账号群成员记录".into())); }
    sqlx::query("INSERT INTO group_members (id, group_id, tg_user_id, joined_at, updated_at) VALUES ($1, $2, $3, $4, $5) ON CONFLICT(group_id, tg_user_id) DO NOTHING")
        .bind(Uuid::new_v4().to_string()).bind(group_id).bind(new_id).bind(now).bind(now)
        .execute(&mut *tx).await.map_err(storage_error)?;
    sqlx::query("SELECT tg_user_id FROM group_members WHERE group_id=$1 AND tg_user_id IN ($2, $3) ORDER BY tg_user_id FOR UPDATE")
        .bind(group_id).bind(old_id).bind(new_id).fetch_all(&mut *tx).await.map_err(storage_error)?;
    let old = sqlx::query("SELECT points, total_checkins, checkin_streak, message_count FROM group_members WHERE group_id=$1 AND tg_user_id=$2")
        .bind(group_id).bind(old_id).fetch_optional(&mut *tx).await.map_err(storage_error)?
        .ok_or_else(|| AppError::NotFound("未找到原账号群成员记录".into()))?;
    let source_points: i64 = old.get("points");
    let old_checkins: i64 = old.get("total_checkins");
    let old_streak: i64 = old.get("checkin_streak");
    let old_messages: i64 = old.get("message_count");
    if source_points <= 0 {
        return Err(AppError::BadRequest("原账号无可用积分可继承".into()));
    }
    if old_checkins < 0 || old_streak < 0 || old_messages < 0 {
        return Err(AppError::Conflict("原账号统计异常，需要人工检查".into()));
    }
    let fee_points = ((source_points as i128 * fee_percent as i128) / 100) as i64;
    let transferred = source_points - fee_points;

    let target = sqlx::query("SELECT points, total_checkins, checkin_streak, message_count FROM group_members WHERE group_id=$1 AND tg_user_id=$2")
        .bind(group_id).bind(new_id).fetch_one(&mut *tx).await.map_err(storage_error)?;
    let target_points: i64 = target.get("points");
    let target_checkins: i64 = target.get("total_checkins");
    let target_streak: i64 = target.get("checkin_streak");
    let target_messages: i64 = target.get("message_count");
    if target_points < 0 || target_checkins < 0 || target_streak < 0 || target_messages < 0 {
        return Err(AppError::Conflict(
            "目标账号积分或统计异常，需要人工检查".into(),
        ));
    }
    let new_balance = target_points
        .checked_add(transferred)
        .ok_or_else(|| AppError::Conflict("目标积分超出允许范围".into()))?;
    let new_checkins = target_checkins
        .checked_add(old_checkins)
        .ok_or_else(|| AppError::Conflict("签到统计超出允许范围".into()))?;
    let new_messages = target_messages
        .checked_add(old_messages)
        .ok_or_else(|| AppError::Conflict("发言统计超出允许范围".into()))?;
    let new_streak = old_streak.max(target_streak);

    sqlx::query("UPDATE group_members SET points=0, total_checkins=0, checkin_streak=0, message_count=0, updated_at=$1 WHERE group_id=$2 AND tg_user_id=$3")
        .bind(now).bind(group_id).bind(old_id).execute(&mut *tx).await.map_err(storage_error)?;
    sqlx::query("UPDATE group_members SET points=$1, total_checkins=$2, checkin_streak=$3, message_count=$4, updated_at=$5 WHERE group_id=$6 AND tg_user_id=$7")
        .bind(new_balance).bind(new_checkins).bind(new_streak).bind(new_messages).bind(now).bind(group_id).bind(new_id)
        .execute(&mut *tx).await.map_err(storage_error)?;
    let out_remark = format!("积分继承转出至 {new_id} (操作人: {operator})");
    let in_remark = format!("继承自 {old_id} (扣除手续费 {fee_points} 分, 操作人: {operator})");
    for (id, user, delta, balance, source, remark) in [
        (
            format!("points-transfer:{request_id}:out"),
            old_id,
            -source_points,
            0,
            "points_inherit_out",
            out_remark,
        ),
        (
            format!("points-transfer:{request_id}:in"),
            new_id,
            transferred,
            new_balance,
            "points_inherit_in",
            in_remark,
        ),
    ] {
        sqlx::query("INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)")
            .bind(id).bind(group_id).bind(user).bind(delta).bind(balance).bind(source).bind(remark).bind(now)
            .execute(&mut *tx).await.map_err(storage_error)?;
    }
    sqlx::query("INSERT INTO points_transfers (request_id, group_id, old_tg_user_id, new_tg_user_id, fee_percent, operator_id, operator_name, source_points, fee_points, transferred, new_balance, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)")
        .bind(request_id).bind(group_id).bind(old_id).bind(new_id).bind(fee_percent).bind(operator_id).bind(operator)
        .bind(source_points).bind(fee_points).bind(transferred).bind(new_balance).bind(now)
        .execute(&mut *tx).await.map_err(storage_error)?;
    let audit_detail = format!("继承 {source_points} 积分：{old_id} → {new_id}，到账 {transferred}，手续费 {fee_points} ({fee_percent}%)，请求 {request_id}");
    sqlx::query("INSERT INTO audit_logs (id, user_id, username, action, target_type, target_id, detail, created_at) VALUES ($1, $2, $3, 'member.points_inherit', 'group', $4, $5, $6)")
        .bind(format!("points-transfer:{request_id}")).bind(operator_id).bind(operator).bind(group_id).bind(audit_detail).bind(now)
        .execute(&mut *tx).await.map_err(storage_error)?;
    tx.commit().await.map_err(storage_error)?;
    Ok((transferred, new_balance))
}
