use crate::engine::moderation::is_group_admin;
use crate::error::AppResult;
use crate::models::{BotRecord, GroupRecord, MallRedeemOutcome};
use crate::state::AppState;
use crate::telegram::{
    escape_html, InlineKeyboardButton, InlineKeyboardMarkup, Message, TelegramClient,
    User as TgUser,
};
use chrono::Utc;

pub async fn handle_shop_command(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
) -> AppResult<()> {
    let items = state.storage.list_mall_items(&group.id, true).await?;
    if items.is_empty() {
        let _ = tg
            .send_message(
                group.tg_chat_id,
                "🛒 本群积分商城暂未上架商品，请等待管理员在后台上架。",
                None,
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    let mut lines = vec![format!(
        "🛒 <b>{} 积分商城</b>\n点击下方按钮使用积分兑换；优先发放可用卡密，卡密池为空时提供人工核销码：\n",
        escape_html(&group.title)
    )];
    let mut rows: Vec<Vec<InlineKeyboardButton>> = Vec::new();

    for (idx, item) in items.iter().enumerate() {
        let stock_text = if item.stock < 0 {
            "不限量".to_string()
        } else {
            format!("余 {} 件", item.stock)
        };
        let desc = if item.description.trim().is_empty() {
            String::new()
        } else {
            format!(" — {}", escape_html(&item.description))
        };
        lines.push(format!(
            "{}. <b>{}</b> | 💰 <code>{}</code> 积分 | 📦 {}{}",
            idx + 1,
            escape_html(&item.title),
            item.cost_points,
            stock_text,
            desc
        ));
        if item.stock != 0 {
            rows.push(vec![InlineKeyboardButton {
                text: format!("🎁 兑换：{} ({} 积分)", item.title, item.cost_points),
                callback_data: Some(format!("mall:redeem:{}", item.id)),
                url: None,
                copy_text: None,
            }]);
        }
    }

    let _ = tg
        .send_message(
            group.tg_chat_id,
            &lines.join("\n"),
            Some("HTML"),
            Some(InlineKeyboardMarkup {
                inline_keyboard: rows,
            }),
            Some(msg.message_id),
            msg.message_thread_id,
        )
        .await;
    Ok(())
}

pub async fn handle_mall_redeem(
    state: &AppState,
    tg: &TelegramClient,
    bot_id: &str,
    callback_id: &str,
    from: &TgUser,
    item_id: &str,
) -> AppResult<()> {
    // Callback IDs identify delivery retries; namespace by bot to avoid
    // collisions across multiple bots. The database commits the entire order.
    let now = Utc::now().timestamp();
    let request_key = format!("{bot_id}:{callback_id}");
    let outcome = match state
        .storage
        .redeem_mall_atomic(bot_id, &request_key, item_id, from.id, &from.display_name(), now)
        .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            let _ = tg.answer_callback_query(callback_id, Some("兑换暂时不可用，请稍后重试。"), true).await;
            return Err(error);
        }
    };
    let (redemption, new_bal, is_cdkey) = match outcome {
        MallRedeemOutcome::Unavailable => {
            let _ = tg.answer_callback_query(callback_id, Some("商品不存在、已下架或已售罄。"), true).await;
            return Ok(());
        }
        MallRedeemOutcome::Insufficient { required, balance } => {
            let _ = tg.answer_callback_query(callback_id, Some(&format!("积分不足！需要 {required} 积分，当前有 {balance} 积分。")), true).await;
            return Ok(());
        }
        MallRedeemOutcome::Success { replayed: true, .. } => {
            let _ = tg.answer_callback_query(callback_id, Some("该兑换已处理，请私聊机器人发送 /myredemptions 查询。"), true).await;
            return Ok(());
        }
        MallRedeemOutcome::Success { redemption, balance_after, is_cdkey, .. } => (redemption, balance_after, is_cdkey),
    };
    let dm_title = if is_cdkey { "🔑 虚拟卡密" } else { "🔑 专属核销码" };
    let delivered = tg
        .send_message(
            from.id,
            &format!(
                "🎉 <b>积分兑换成功！</b>\n\n🎁 商品：<b>{}</b>\n💰 消耗积分：<b>{}</b>（剩余：{}）\n{}：<code>{}</code>",
                escape_html(&redemption.item_title),
                redemption.cost_points,
                new_bal,
                dm_title,
                escape_html(&redemption.redeem_code)
            ),
            Some("HTML"),
            None,
            None,
            None,
        )
        .await.is_ok();
    if let Err(error) = state.storage.mark_mall_delivery(&request_key, delivered, Utc::now().timestamp()).await {
        tracing::warn!(error = %error, "Failed to update redemption delivery state");
    }
    let text = if delivered { "✅ 兑换成功，凭证已私信发送。" } else { "✅ 兑换成功。请私聊机器人发送 /myredemptions 获取凭证。" };
    let _ = tg.answer_callback_query(callback_id, Some(text), true).await;

    Ok(())
}

/// Retrieve committed orders in a private chat, scoped to the sender and bot.
pub async fn handle_my_redemptions(state: &AppState, bot: &BotRecord, tg: &TelegramClient, sender: &TgUser) -> AppResult<()> {
    let orders = state.storage.list_user_redemptions(&bot.id, sender.id, 10).await?;
    let mut text = "🛒 <b>最近兑换记录</b>".to_string();
    let mut delivered_ids = Vec::new();
    if orders.is_empty() { text.push_str("\n暂无兑换记录。"); }
    for order in orders {
        let label = if order.used_by == "AutoCDKey" { "虚拟卡密" } else { "人工核销码" };
        let line = format!("\n\n🎁 {}\n🔑 {}：<code>{}</code>", escape_html(&order.item_title), label, escape_html(&order.redeem_code));
        if text.len() + line.len() > 3500 { break; }
        text.push_str(&line);
        delivered_ids.push(order.id);
    }
    tg.send_message(sender.id, &text, Some("HTML"), None, None, None).await?;
    if !delivered_ids.is_empty() {
        if let Err(error) = state.storage.mark_user_redemptions_delivered(&bot.id, sender.id, &delivered_ids, Utc::now().timestamp()).await {
            tracing::warn!(error = %error, "Failed to record redemption retrieval");
        }
    }
    Ok(())
}

pub async fn handle_use_code_command(
    state: &AppState,
    group: Option<&GroupRecord>,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    args: &str,
) -> AppResult<()> {
    if let Some(g) = group {
        let anonymous=crate::engine::admin_group::is_anonymous_group_admin_message(msg) && msg.chat.id==g.tg_chat_id;
        if !anonymous && !is_group_admin(tg, g.tg_chat_id, sender.id).await {
            let _ = tg
                .send_message(
                    g.tg_chat_id,
                    "❌ 仅群管理员可执行核销操作。",
                    None,
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
            return Ok(());
        }
    } else {
        let _ = tg.send_message(msg.chat.id, "请在商品所属群组中由管理员核销。", None, None, Some(msg.message_id), None).await;
        return Ok(());
    }

    let code = args.trim().to_uppercase();
    if code.is_empty() {
        let _ = tg
            .send_message(
                msg.chat.id,
                "ℹ️ 用法：<code>/use EW-XXXXXXXX</code>",
                Some("HTML"),
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    let Some(redemption) = state.storage.get_redemption_by_code(&code).await? else {
        let _ = tg
            .send_message(
                msg.chat.id,
                "❌ 未找到该核销码，请检查输入是否正确。",
                None,
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    };

    if group.map(|g| g.id.as_str()) != Some(redemption.group_id.as_str()) {
        let _ = tg.send_message(msg.chat.id, "❌ 该核销码不属于当前群组。", None, None, Some(msg.message_id), msg.message_thread_id).await;
        return Ok(());
    }

    if redemption.status != "pending" {
        let _ = tg
            .send_message(
                msg.chat.id,
                &format!(
                    "⚠️ 核销码 <code>{}</code> 已被处理（状态：{}，核销人：{}）。",
                    escape_html(&code),
                    redemption.status,
                    escape_html(&redemption.used_by)
                ),
                Some("HTML"),
                None,
                Some(msg.message_id),
                msg.message_thread_id,
            )
            .await;
        return Ok(());
    }

    let operator=if crate::engine::admin_group::is_anonymous_group_admin_message(msg) {"Telegram 匿名管理员".to_string()} else {sender.display_name()};
    let used = state
        .storage
        .mark_mall_redemption_used_atomic(&redemption.id, &operator, Utc::now().timestamp())
        .await?;
    if !used {
        let _ = tg.send_message(msg.chat.id, "⚠️ 核销码已被其他操作处理。", None, None, Some(msg.message_id), msg.message_thread_id).await;
        return Ok(());
    }

    let _ = tg
        .send_message(
            msg.chat.id,
            &format!(
                "✅ <b>核销成功！</b>\n\n🔑 核销码：<code>{}</code>\n🎁 商品：<b>{}</b>\n👤 兑换人：{}\n👮 核销人：{}",
                escape_html(&code),
                escape_html(&redemption.item_title),
                escape_html(if redemption.display_name.trim().is_empty() || redemption.display_name.trim().parse::<i64>().is_ok() { "未知用户" } else { &redemption.display_name }),
                escape_html(&operator)
            ),
            Some("HTML"),
            None,
            Some(msg.message_id),
            msg.message_thread_id,
        )
        .await;
    Ok(())
}
