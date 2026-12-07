use crate::engine::points::grant_points;
use crate::error::AppResult;
use crate::models::{BotRecord, GroupMember, GroupRecord, PendingVerification, ScheduledJob};
use crate::state::AppState;
use crate::telegram::{
    escape_html, InlineKeyboardButton, InlineKeyboardMarkup, TelegramClient, User as TgUser,
};
use chrono::Utc;
use rand::seq::SliceRandom;
use rand::Rng;
use serde_json::json;
use uuid::Uuid;

const EMOJI_BANK: &[(&str, &str)] = &[
    ("🍎", "苹果"),
    ("🚀", "火箭"),
    ("🐱", "小猫"),
    ("⚽", "足球"),
    ("🌻", "向日葵"),
    ("🎸", "吉他"),
    ("🍕", "披萨"),
    ("🚗", "汽车"),
];

pub async fn start_join_verification(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    user: &TgUser,
    member: &GroupMember,
) -> AppResult<()> {
    if user.is_bot || member.is_whitelisted || !group.settings.verify_enabled {
        if !user.is_bot {
            send_welcome(state, bot, tg, group, user).await.ok();
            try_reward_referral(state, group, tg, user).await.ok();
        }
        return Ok(());
    }

    let now = Utc::now().timestamp();
    let expires_at = now + group.settings.verify_timeout_secs.max(30);
    let verify_id = Uuid::new_v4().to_string();

    // Mute user until verified
    let _ = tg
        .restrict_chat_member(group.tg_chat_id, user.id, false, Some(expires_at + 60))
        .await;

    let (prompt_text, expected, keyboard) = build_challenge(&verify_id, &group.settings.verify_mode);

    let text = format!(
        "🛡 <b>入群真人验证</b>\n\n欢迎 {}！\n{}\n\n⏳ 请在 <b>{} 秒</b> 内点击正确按钮完成验证，超时将被移出群组。",
        user.mention_html(),
        prompt_text,
        group.settings.verify_timeout_secs
    );

    let sent = tg
        .send_message(
            group.tg_chat_id,
            &text,
            Some("HTML"),
            Some(keyboard),
            None,
            None,
        )
        .await?;

    let pv = PendingVerification {
        id: verify_id.clone(),
        bot_id: bot.id.clone(),
        group_id: group.id.clone(),
        tg_chat_id: group.tg_chat_id,
        tg_user_id: user.id,
        verify_msg_id: sent.message_id,
        challenge_type: group.settings.verify_mode.clone(),
        expected_answer: expected,
        attempts: 0,
        max_attempts: group.settings.verify_max_attempts.max(1),
        expires_at,
        status: "pending".to_string(),
        created_at: now,
    };
    state.storage.create_verification(&pv).await?;

    // Schedule timeout job
    let job = ScheduledJob {
        id: Uuid::new_v4().to_string(),
        job_type: "verify_timeout".to_string(),
        payload_json: json!({ "verification_id": verify_id }).to_string(),
        run_at: expires_at,
        status: "pending".to_string(),
        last_error: None,
        created_at: now,
    };
    state.storage.enqueue_job(&job).await?;
    Ok(())
}

fn build_challenge(verify_id: &str, mode: &str) -> (String, String, InlineKeyboardMarkup) {
    let mut rng = rand::thread_rng();
    match mode {
        "button" => {
            let kb = InlineKeyboardMarkup {
                inline_keyboard: vec![vec![InlineKeyboardButton {
                    text: "✅ 我是真人，点击验证".to_string(),
                    callback_data: Some(format!("verify:{verify_id}:ok")),
                    url: None,
                    copy_text: None,
                }]],
            };
            ("请点击下方按钮完成验证：".to_string(), "ok".to_string(), kb)
        }
        "emoji" => {
            let mut choices: Vec<(&str, &str)> = EMOJI_BANK.to_vec();
            choices.shuffle(&mut rng);
            let picked = &choices[..4];
            let target = picked[rng.gen_range(0..4)];
            let buttons: Vec<InlineKeyboardButton> = picked
                .iter()
                .map(|(emoji, _)| InlineKeyboardButton {
                    text: (*emoji).to_string(),
                    callback_data: Some(format!("verify:{verify_id}:{emoji}")),
                    url: None,
                    copy_text: None,
                })
                .collect();
            (
                format!("请选出代表「<b>{}</b>」的图标：", target.1),
                target.0.to_string(),
                InlineKeyboardMarkup {
                    inline_keyboard: vec![buttons],
                },
            )
        }
        _ => {
            // math (default)
            let a: i32 = rng.gen_range(3..25);
            let b: i32 = rng.gen_range(2..20);
            let ans = a + b;
            let mut opts = vec![ans];
            while opts.len() < 4 {
                let fake = ans + rng.gen_range(-8..=8);
                if fake > 0 && !opts.contains(&fake) {
                    opts.push(fake);
                }
            }
            opts.shuffle(&mut rng);
            let buttons: Vec<InlineKeyboardButton> = opts
                .into_iter()
                .map(|n| InlineKeyboardButton {
                    text: n.to_string(),
                    callback_data: Some(format!("verify:{verify_id}:{n}")),
                    url: None,
                    copy_text: None,
                })
                .collect();
            (
                format!("请计算：<b>{a} + {b} = ?</b>"),
                ans.to_string(),
                InlineKeyboardMarkup {
                    inline_keyboard: vec![buttons],
                },
            )
        }
    }
}

pub async fn handle_verify_callback(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    callback_id: &str,
    from: &TgUser,
    verify_id: &str,
    answer: &str,
) -> AppResult<()> {
    let Some(mut pv) = state.storage.get_verification_by_id(verify_id).await? else {
        let _ = tg
            .answer_callback_query(callback_id, Some("验证会话已失效"), true)
            .await;
        return Ok(());
    };

    if pv.tg_user_id != from.id {
        let _ = tg
            .answer_callback_query(callback_id, Some("这不是你的验证按钮哦"), true)
            .await;
        return Ok(());
    }

    if pv.status != "pending" {
        let _ = tg
            .answer_callback_query(callback_id, Some("该验证已结束"), false)
            .await;
        return Ok(());
    }

    let now = Utc::now().timestamp();
    if now > pv.expires_at {
        pv.status = "expired".to_string();
        state.storage.update_verification(&pv).await?;
        let _ = tg
            .answer_callback_query(callback_id, Some("验证已超时"), true)
            .await;
        return Ok(());
    }

    if answer == pv.expected_answer {
        pv.status = "passed".to_string();
        state.storage.update_verification(&pv).await?;

        // Unmute user
        let _ = tg
            .restrict_chat_member(pv.tg_chat_id, pv.tg_user_id, true, None)
            .await;
        let _ = tg
            .answer_callback_query(callback_id, Some("✅ 验证通过，欢迎入群！"), false)
            .await;
        let _ = tg.delete_message(pv.tg_chat_id, pv.verify_msg_id).await;

        if let Some(group) = state.storage.get_group(&pv.group_id).await? {
            send_welcome(state, bot, tg, &group, from).await.ok();
            try_reward_referral(state, &group, tg, from).await.ok();
        }
    } else {
        pv.attempts += 1;
        if pv.attempts >= pv.max_attempts {
            pv.status = "failed".to_string();
            state.storage.update_verification(&pv).await?;
            let _ = tg
                .answer_callback_query(callback_id, Some("❌ 验证失败次数过多，已被移出群组"), true)
                .await;
            let _ = tg.delete_message(pv.tg_chat_id, pv.verify_msg_id).await;
            // Kick (ban + unban so they can retry later)
            let _ = tg.ban_chat_member(pv.tg_chat_id, pv.tg_user_id, Some(now + 60)).await;
            let _ = tg.unban_chat_member(pv.tg_chat_id, pv.tg_user_id, true).await;
        } else {
            state.storage.update_verification(&pv).await?;
            let left = pv.max_attempts - pv.attempts;
            let _ = tg
                .answer_callback_query(
                    callback_id,
                    Some(&format!("❌ 答案错误，还剩 {left} 次机会")),
                    true,
                )
                .await;
        }
    }

    let _ = bot;
    Ok(())
}

pub async fn process_verify_timeout(state: &AppState, verification_id: &str) -> AppResult<()> {
    let Some(mut pv) = state.storage.get_verification_by_id(verification_id).await? else {
        return Ok(());
    };
    if pv.status != "pending" {
        return Ok(());
    }
    pv.status = "expired".to_string();
    state.storage.update_verification(&pv).await?;

    if let Some(bot) = state.storage.get_bot(&pv.bot_id).await? {
        if let Ok(tg) = state.tg_client(&bot) {
            let now = Utc::now().timestamp();
            let _ = tg.delete_message(pv.tg_chat_id, pv.verify_msg_id).await;
            let _ = tg
                .ban_chat_member(pv.tg_chat_id, pv.tg_user_id, Some(now + 60))
                .await;
            let _ = tg.unban_chat_member(pv.tg_chat_id, pv.tg_user_id, true).await;
        }
    }
    Ok(())
}

async fn send_welcome(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    group: &GroupRecord,
    user: &TgUser,
) -> AppResult<()> {
    let tpl = group.settings.welcome_text.trim();
    if tpl.is_empty() {
        return Ok(());
    }
    let text = tpl
        .replace("{user}", &user.mention_html())
        .replace("{mention}", &user.mention_html())
        .replace("{first_name}", &escape_html(&user.first_name))
        .replace("{username}", &escape_html(user.username.as_deref().unwrap_or("")))
        .replace("{user_id}", &user.id.to_string())
        .replace("{group}", &escape_html(&group.title))
        .replace("{group_name}", &escape_html(&group.title));
    if let Ok(sent) = tg
        .send_message(group.tg_chat_id, &text, Some("HTML"), None, None, None)
        .await
    {
        if group.settings.welcome_delete_secs > 0 {
            let now = Utc::now().timestamp();
            let _ = state
                .storage
                .enqueue_job(&ScheduledJob {
                    id: Uuid::new_v4().to_string(),
                    job_type: "delete_message".into(),
                    payload_json: json!({
                        "bot_id": bot.id,
                        "chat_id": group.tg_chat_id,
                        "message_id": sent.message_id,
                    })
                    .to_string(),
                    run_at: now + group.settings.welcome_delete_secs,
                    status: "pending".into(),
                    last_error: None,
                    created_at: now,
                })
                .await;
        }
    }
    Ok(())
}

async fn try_reward_referral(
    state: &AppState,
    group: &GroupRecord,
    tg: &TelegramClient,
    invitee: &TgUser,
) -> AppResult<()> {
    if !group.settings.referral_enabled || group.settings.referral_reward_points <= 0 {
        return Ok(());
    }
    if let Some(referral) = state
        .storage
        .get_pending_referral(&group.id, invitee.id)
        .await?
    {
        let reward = group.settings.referral_reward_points;
        state
            .storage
            .mark_referral_rewarded(&referral.id, reward)
            .await?;
        let new_bal = grant_points(
            state,
            &group.id,
            referral.referrer_tg_id,
            reward,
            "referral",
            &format!("成功邀请 {} 入群", invitee.display_name()),
        )
        .await?;
        let _ = tg
            .send_message(
                group.tg_chat_id,
                &format!(
                    "🎁 邀请奖励已发放！感谢邀请 {} 入群，获得 <b>+{}</b> 积分（当前余额：{}）。",
                    invitee.mention_html(),
                    reward,
                    new_bal
                ),
                Some("HTML"),
                None,
                None,
                None,
            )
            .await;
    }
    Ok(())
}
