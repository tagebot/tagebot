use crate::engine::points::{grant_points, group_today_date};
use crate::error::{AppError, AppResult};
use crate::models::{BotRecord, GroupMember, GroupRecord, RedPacket, RedPacketClaim, UserStreak};
use crate::state::AppState;
use crate::telegram::{
    escape_html, InlineKeyboardButton, InlineKeyboardMarkup, Message, TelegramClient,
    User as TgUser,
};
use chrono::Utc;
use rand::Rng;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

static DROP_LAST_AT: OnceLock<Mutex<HashMap<i64, i64>>> = OnceLock::new();
static ACTIVE_DROPS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// Pure double-mean algorithm for Lucky / Equal red packet splitting.
/// Guarantees every claim >= 1 and exact sum conservation.
pub fn compute_red_packet_amount(
    packet_type: &str,
    remaining_points: i64,
    remaining_count: i64,
) -> i64 {
    if remaining_count <= 1 || remaining_points <= 1 {
        return remaining_points.max(0);
    }
    if packet_type == "equal" {
        return (remaining_points / remaining_count).max(1);
    }
    // Double-mean (二倍均值法)
    let max_safe = (remaining_points - (remaining_count - 1)).max(1);
    let double_mean = (((remaining_points as i128 * 2) / remaining_count as i128)
        .min(i64::MAX as i128) as i64).max(1);
    let upper = double_mean.min(max_safe);
    if upper <= 1 {
        return 1;
    }
    rand::thread_rng().gen_range(1..=upper)
}

/// Pure calculation for points inheritance with fee percentage (0..100).
pub fn calculate_inherit_amount(source_points: i64, fee_percent: i64) -> (i64, i64) {
    let pts = source_points.max(0);
    let pct = fee_percent.clamp(0, 100);
    let fee = ((pts as i128 * pct as i128) / 100) as i64;
    (pts - fee, fee)
}

/// M4-05: `/hb <总积分> <份数> [equal|口令]`
pub async fn handle_create_red_packet(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    _member: &GroupMember,
    args: &str,
) -> AppResult<()> {
    let feedback = tg.with_ephemeral_target(group.tg_chat_id,sender.id);
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.len() < 2 {
        let _ = feedback
            .send_message(
                group.tg_chat_id,
                "🧧 <b>发积分红包用法</b>：\n• 拼手气红包：<code>/hb 100 5</code>（100积分分5份）\n• 等额红包：<code>/hb 100 5 equal</code>\n• 口令红包：<code>/hb 100 5 新年快乐</code>",
                Some("HTML"),
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    let total_points: i64 = parts[0].parse().unwrap_or(0);
    let total_count: i64 = parts[1].parse().unwrap_or(0);
    if total_points < 1 || total_count < 1 || total_count > 100 || total_points < total_count {
        let _ = feedback
            .send_message(
                group.tg_chat_id,
                "❌ 参数错误：总积分必须 ≥ 份数，且份数范围为 1~100。",
                None,
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    let (packet_type, password) = if let Some(extra) = parts.get(2) {
        if extra.eq_ignore_ascii_case("equal") {
            ("equal".to_string(), String::new())
        } else {
            ("password".to_string(), parts[2..].join(" "))
        }
    } else {
        ("lucky".to_string(), String::new())
    };

    let now = Utc::now().timestamp();
    let expires_at = now + 86400; // 24h expiry
    let packet_id = if msg.message_id>0 { red_packet_id(&bot.id,&group.id,msg.message_id) } else {
        let update_id=msg.extra.get("__tagebot_update_id").and_then(|v|v.as_i64()).filter(|id|*id>0).ok_or_else(||AppError::BadRequest("无法确认红包指令的唯一标识".into()))?;
        red_packet_update_id(&bot.id,&group.id,update_id)
    };

    let packet = RedPacket {
        id: packet_id.clone(),
        bot_id: bot.id.clone(),
        group_id: group.id.clone(),
        tg_chat_id: group.tg_chat_id,
        tg_message_id: 0,
        creator_tg_id: sender.id,
        creator_name: sender.display_name(),
        packet_type: packet_type.clone(),
        password: password.clone(),
        total_points,
        remaining_points: total_points,
        total_count,
        remaining_count: total_count,
        expires_at,
        status: "active".into(),
        created_at: now,
    };

    match state.storage.create_packet_accounted(&packet).await {
        Ok(true) => {}
        Ok(false) => return Ok(()), // Telegram retried an already-created message.
        Err(AppError::BadRequest(reason)) => {
            let _ = feedback.send_message(group.tg_chat_id, &format!("❌ {reason}"), None, None,
                Some(msg.message_id), msg.message_thread_id).await;
            return Ok(());
        }
        Err(err) => return Err(err),
    }

    // The packet, creator debit, ledger and expiry job are already durable.
    // If sending fails, atomically refund the unposted packet. Even when the
    // network timed out after Telegram sent it, its button can no longer pay.
    let (text, kb) = format_red_packet_card(&packet, &[]);
    match tg
        .send_message(
            group.tg_chat_id,
            &text,
            Some("HTML"),
            kb,
            None,
            msg.message_thread_id,
        )
        .await {
        Ok(sent) => {
            // Never write back an old snapshot of the packet balance here: a
            // claimant may already have received funds while the send awaited.
            state.storage.set_packet_message_id(&packet.id, sent.message_id).await?;
        }
        Err(_) => {
            if let Some((_, refunded)) = state.storage.cancel_unpublished_packet(&packet.id, Utc::now().timestamp()).await? {
                let _ = feedback.send_message(group.tg_chat_id,
                    &format!("❌ 红包发送失败，已退回 {refunded} 积分。"), None, None,
                    Some(msg.message_id), msg.message_thread_id).await;
            }
        }
    }
    Ok(())
}

/// Telegram message IDs are unique within a chat; include bot and group scope.
/// A compact deterministic ID keeps retries idempotent and fits callback_data.
fn red_packet_id(bot_id: &str, group_id: &str, message_id: i64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"red-packet-v1\0");
    hasher.update(bot_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(group_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(message_id.to_be_bytes());
    hex::encode(&hasher.finalize()[..16])
}

/// Ephemeral message IDs can be reused; webhook update IDs are stable across
/// retries. Keep a separate hash namespace from legacy public message IDs.
fn red_packet_update_id(bot_id:&str,group_id:&str,update_id:i64)->String {
    let mut hasher=Sha256::new();hasher.update(b"red-packet-update-v1\0");hasher.update(bot_id.as_bytes());hasher.update(b"\0");hasher.update(group_id.as_bytes());hasher.update(b"\0");hasher.update(update_id.to_be_bytes());hex::encode(&hasher.finalize()[..16])
}

fn format_red_packet_card(
    p: &RedPacket,
    claims: &[RedPacketClaim],
) -> (String, Option<InlineKeyboardMarkup>) {
    let type_label = match p.packet_type.as_str() {
        "equal" => "等额红包",
        "password" => "口令红包",
        _ => "拼手气红包",
    };
    let claimed_cnt = p.total_count - p.remaining_count;
    let status_line = match p.status.as_str() {
        "finished" => "🏁 <b>红包已被抢完！</b>".to_string(),
        "expired" => "⏰ <b>红包已过期，余款已退回发起人。</b>".to_string(),
        _ => format!("📦 剩余：<b>{} / {}</b> 份", p.remaining_count, p.total_count),
    };

    let best_id = if p.status == "finished" && claims.len() > 1 {
        claims
            .iter()
            .max_by_key(|c| c.amount)
            .map(|c| c.tg_user_id)
    } else {
        None
    };

    let claim_lines = if claims.is_empty() {
        String::new()
    } else {
        let rows: Vec<String> = claims
            .iter()
            .take(15)
            .map(|c| {
                let crown = if best_id == Some(c.tg_user_id) {
                    " 👑手气最佳"
                } else {
                    ""
                };
                format!(
                    "• {} 抢到 <b>{}</b> 分{}",
                    escape_html(&c.display_name),
                    c.amount,
                    crown
                )
            })
            .collect();
        format!("\n\n📋 <b>领取记录 ({claimed_cnt})</b>：\n{}", rows.join("\n"))
    };

    let pw_hint = if p.packet_type == "password" && !p.password.is_empty() {
        format!("\n🔑 口令：<code>{}</code>", escape_html(&p.password))
    } else {
        String::new()
    };

    let text = format!(
        "🧧 <b>{} 发出了一个{}！</b>\n\n💰 总金额：<b>{}</b> 积分（共 {} 份）{}\n{}{}",
        escape_html(&p.creator_name),
        type_label,
        p.total_points,
        p.total_count,
        pw_hint,
        status_line,
        claim_lines
    );

    let kb = if p.status == "active" && p.remaining_count > 0 {
        Some(InlineKeyboardMarkup {
            inline_keyboard: vec![vec![InlineKeyboardButton {
                text: format!("🧧 立即抢红包（剩 {} 份）", p.remaining_count),
                callback_data: Some(format!("hb:claim:{}", p.id)),
                url: None,
                copy_text: None,
            }]],
        })
    } else {
        None
    };

    (text, kb)
}

pub async fn handle_claim_red_packet(
    state: &AppState,
    tg: &TelegramClient,
    callback_id: &str,
    from: &TgUser,
    packet_id: &str,
) -> AppResult<()> {
    let Some(packet) = state.storage.get_red_packet(packet_id).await? else {
        let _ = tg
            .answer_callback_query(callback_id, Some("红包不存在"), true)
            .await;
        return Ok(());
    };
    if packet.status != "active" || packet.remaining_count <= 0 {
        let _ = tg
            .answer_callback_query(callback_id, Some("手慢了，红包已被抢完或已过期！"), true)
            .await;
        return Ok(());
    }

    let amount = compute_red_packet_amount(
        &packet.packet_type,
        packet.remaining_points,
        packet.remaining_count,
    );
    let claim = RedPacketClaim {
        id: Uuid::new_v4().to_string(),
        packet_id: packet.id.clone(),
        tg_user_id: from.id,
        display_name: from.display_name(),
        amount,
        created_at: Utc::now().timestamp(),
    };

    let Some((updated_packet, amount, new_bal)) = state
        .storage
        .claim_packet_accounted(&packet.id, &claim)
        .await?
    else {
        let _ = tg
            .answer_callback_query(callback_id, Some("你已经领过这个红包或红包已抢完！"), true)
            .await;
        return Ok(());
    };

    let _ = tg
        .answer_callback_query(
            callback_id,
            Some(&format!("🎉 恭喜抢到 +{amount} 积分！（当前余额：{new_bal}）")),
            true,
        )
        .await;

    let claims = state.storage.list_red_packet_claims(&packet.id).await?;
    let (card_text, kb) = format_red_packet_card(&updated_packet, &claims);
    if updated_packet.tg_message_id > 0 {
        let _ = tg
            .edit_message_text(
                updated_packet.tg_chat_id,
                updated_packet.tg_message_id,
                &card_text,
                Some("HTML"),
                kb,
            )
            .await;
    }
    Ok(())
}

pub async fn process_red_packet_expire(state: &AppState, packet_id: &str) -> AppResult<()> {
    let Some((packet, _refund)) = state.storage.expire_packet_accounted(packet_id, Utc::now().timestamp()).await? else {
        return Ok(());
    };

    if let Some(bot) = state.storage.get_bot(&packet.bot_id).await? {
        if let Ok(tg) = state.tg_client(&bot) {
            let claims = state.storage.list_red_packet_claims(&packet.id).await?;
            let (text, _) = format_red_packet_card(&packet, &claims);
            if packet.tg_message_id > 0 {
                let _ = tg
                    .edit_message_text(packet.tg_chat_id, packet.tg_message_id, &text, Some("HTML"), None)
                    .await;
            }
        }
    }
    Ok(())
}

/// M2-10: Chat cost check before message passes through engagement.
/// Returns true if user lacked points and message was deleted.
pub async fn check_and_charge_chat_cost(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &mut GroupMember,
) -> AppResult<bool> {
    let cfg = &group.settings.chat_cost;
    if !cfg.enabled || member.is_whitelisted {
        return Ok(false);
    }
    let text = msg.text.as_deref().or(msg.caption.as_deref()).unwrap_or("");
    let has_link = super::moderation::contains_link(msg, text);
    let cost = if has_link && cfg.cost_with_link > 0 {
        cfg.cost_with_link
    } else {
        cfg.cost_per_message
    };
    if cost <= 0 {
        return Ok(false);
    }
    // Do not charge an administrator when Telegram cannot verify their role.
    let chat_member = tg.get_chat_member(group.tg_chat_id, sender.id).await?;
    if matches!(chat_member.status.as_str(), "administrator" | "creator") {
        return Ok(false);
    }
    let entry = crate::models::PointsLedger {
        id: format!("chat-cost:{}:{}", group.id, msg.message_id),
        group_id: group.id.clone(), tg_user_id: sender.id, delta: -cost,
        balance_after: 0, source: "chat_cost".into(), remark: "发言积分消耗".into(),
        created_at: Utc::now().timestamp(),
    };
    match state.storage.atomic_charge_message(&entry).await? {
        Some(balance) => { member.points = balance; Ok(false) }
        None => {
            match tg.delete_message(group.tg_chat_id, msg.message_id).await {
                Ok(true) => {},
                Ok(false) => tracing::warn!(group_id = %group.id, message_id = msg.message_id,
                    "Telegram did not confirm deletion after insufficient chat points"),
                Err(error) => tracing::warn!(group_id = %group.id, message_id = msg.message_id, error = %error,
                    "Failed to delete message after insufficient chat points"),
            }
            Ok(true)
        }
    }
}

/// M2-08: Update daily speech streak & award milestone bonus (3 / 7 / 30 days).
pub async fn update_speech_streak(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    sender: &TgUser,
    thread_id: Option<i64>,
) -> AppResult<()> {
    let cfg = &group.settings.speech_streak;
    if !cfg.enabled {
        return Ok(());
    }
    let (today, yesterday) = group_today_date(group.settings.timezone_offset_hours);
    let now = Utc::now().timestamp();

    let mut streak = state
        .storage
        .get_user_streak(&group.id, sender.id)
        .await?
        .unwrap_or(UserStreak {
            group_id: group.id.clone(),
            tg_user_id: sender.id,
            current_streak: 0,
            max_streak: 0,
            last_active_date: String::new(),
            updated_at: now,
        });

    if streak.last_active_date == today {
        return Ok(());
    }

    if streak.last_active_date == yesterday {
        streak.current_streak += 1;
    } else {
        streak.current_streak = 1;
    }
    streak.max_streak = streak.max_streak.max(streak.current_streak);
    streak.last_active_date = today;
    streak.updated_at = now;
    state.storage.upsert_user_streak(&streak).await?;

    let bonus = match streak.current_streak {
        3 => cfg.milestone_3_bonus,
        7 => cfg.milestone_7_bonus,
        30 => cfg.milestone_30_bonus,
        _ => 0,
    };
    if bonus > 0 {
        let bal = grant_points(
            state,
            &group.id,
            sender.id,
            bonus,
            "speech_streak",
            &format!("连续发言火花达到 {} 天里程碑", streak.current_streak),
        )
        .await?;
        let _ = tg
            .send_message(
                group.tg_chat_id,
                &format!(
                    "🔥 <b>发言火花里程碑！</b>\n{} 已连续活跃发言 <b>{}</b> 天，获得额外奖励 <b>+{}</b> 积分（当前余额：{}）！",
                    sender.mention_html(),
                    streak.current_streak,
                    bonus,
                    bal
                ),
                Some("HTML"),
                None,
                None,
                thread_id,
            )
            .await;
    }
    Ok(())
}

/// M2-07: Random point drop chest on valid messages.
pub async fn maybe_trigger_random_drop(
    group: &GroupRecord,
    tg: &TelegramClient,
    thread_id: Option<i64>,
) -> AppResult<()> {
    let cfg = &group.settings.random_drop;
    if !cfg.enabled || cfg.chance_percent <= 0 || cfg.max_points <= 0 {
        return Ok(());
    }
    let now = Utc::now().timestamp();
    {
        let map = DROP_LAST_AT.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        let last = *guard.get(&group.tg_chat_id).unwrap_or(&0);
        if now - last < cfg.cooldown_secs.max(10) {
            return Ok(());
        }
        let roll: i64 = rand::thread_rng().gen_range(1..=100);
        if roll > cfg.chance_percent.clamp(1, 100) {
            return Ok(());
        }
        guard.insert(group.tg_chat_id, now);
    }

    let min_p = cfg.min_points.max(1);
    let max_p = cfg.max_points.max(min_p);
    let amount = rand::thread_rng().gen_range(min_p..=max_p);
    let drop_key = Uuid::new_v4().to_string()[..8].to_string();
    {
        let drops = ACTIVE_DROPS.get_or_init(|| Mutex::new(HashSet::new()));
        drops.lock().unwrap_or_else(|e| e.into_inner()).insert(drop_key.clone());
    }

    let kb = InlineKeyboardMarkup {
        inline_keyboard: vec![vec![InlineKeyboardButton {
            text: format!("🎟️ 立即抢夺宝箱 (+{amount} 积分)"),
            callback_data: Some(format!("drop:claim:{}:{}:{drop_key}", group.id, amount)),
            url: None,
            copy_text: None,
        }]],
    };
    let _ = tg
        .send_message(
            group.tg_chat_id,
            &format!("🎁 <b>天降积分宝箱！</b>\n内含 <b>{amount}</b> 积分，手快有手慢无！"),
            Some("HTML"),
            Some(kb),
            None,
            thread_id,
        )
        .await;
    Ok(())
}

pub async fn handle_claim_random_drop(
    state: &AppState,
    tg: &TelegramClient,
    callback_id: &str,
    from: &TgUser,
    msg: Option<&Message>,
    group_id: &str,
    amount: i64,
    drop_key: &str,
) -> AppResult<()> {
    let claimed = {
        let drops = ACTIVE_DROPS.get_or_init(|| Mutex::new(HashSet::new()));
        drops.lock().unwrap_or_else(|e| e.into_inner()).remove(drop_key)
    };
    if !claimed {
        let _ = tg
            .answer_callback_query(callback_id, Some("手慢一步，宝箱已被他人抢走！"), true)
            .await;
        return Ok(());
    }

    let bal = grant_points(state, group_id, from.id, amount, "random_drop", "抢夺天降积分宝箱").await?;
    let _ = tg
        .answer_callback_query(
            callback_id,
            Some(&format!("🎉 恭喜抢到宝箱 +{amount} 积分！（余额：{bal}）")),
            true,
        )
        .await;
    if let Some(m) = msg {
        let _ = tg
            .edit_message_text(
                m.chat.id,
                m.message_id,
                &format!(
                    "🎁 <b>天降积分宝箱已被 {} 抢走！</b>（+{} 积分）",
                    from.mention_html(),
                    amount
                ),
                Some("HTML"),
                None,
            )
            .await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lucky_red_packet_conservation() {
        let mut rem_pts = 100i64;
        let mut rem_cnt = 10i64;
        let mut sum = 0i64;
        while rem_cnt > 0 {
            let amt = compute_red_packet_amount("lucky", rem_pts, rem_cnt);
            assert!(amt >= 1, "each claim must be >= 1");
            assert!(amt <= rem_pts, "cannot exceed remaining");
            rem_pts -= amt;
            rem_cnt -= 1;
            sum += amt;
        }
        assert_eq!(sum, 100);
        assert_eq!(rem_pts, 0);
    }

    #[test]
    fn test_equal_red_packet_conservation() {
        let mut rem_pts = 50i64;
        let mut rem_cnt = 5i64;
        let mut sum = 0i64;
        while rem_cnt > 0 {
            let amt = compute_red_packet_amount("equal", rem_pts, rem_cnt);
            assert_eq!(amt, 10);
            rem_pts -= amt;
            rem_cnt -= 1;
            sum += amt;
        }
        assert_eq!(sum, 50);
    }

    #[test]
    fn packet_id_is_stable_scoped_and_fits_callback_data() {
        let id = red_packet_id("bot-a", "group-a", 42);
        assert_eq!(id, red_packet_id("bot-a", "group-a", 42));
        assert_ne!(id, red_packet_id("bot-b", "group-a", 42));
        assert_ne!(id, red_packet_id("bot-a", "group-b", 42));
        assert_ne!(id, red_packet_id("bot-a", "group-a", 43));
        assert_ne!(id, red_packet_update_id("bot-a", "group-a", 42));
        assert_eq!(red_packet_update_id("bot-a", "group-a", 42),red_packet_update_id("bot-a", "group-a", 42));
        assert_ne!(red_packet_update_id("bot-a", "group-a", 42),red_packet_update_id("bot-a", "group-a", 43));
        assert!(format!("hb:claim:{id}").len() <= 64);
    }

    #[test]
    fn lucky_red_packet_amount_does_not_overflow() {
        let amount = compute_red_packet_amount("lucky", i64::MAX, 2);
        assert!((1..i64::MAX).contains(&amount));
    }

    #[test]
    fn test_calculate_inherit_amount() {
        assert_eq!(calculate_inherit_amount(1000, 10), (900, 100));
        assert_eq!(calculate_inherit_amount(1000, 0), (1000, 0));
        assert_eq!(calculate_inherit_amount(-50, 10), (0, 0));
    }
}
