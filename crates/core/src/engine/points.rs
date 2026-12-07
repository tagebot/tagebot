use crate::error::{AppError, AppResult};
use crate::models::{
    BotRecord, CheckinRecord, CustomButton, GroupMember, GroupRecord, PointsLedger, ScheduledJob,
};
use crate::state::AppState;
use crate::telegram::{
    escape_html, InlineKeyboardButton, InlineKeyboardMarkup, Message, TelegramClient,
    User as TgUser,
};
use chrono::{Datelike, Duration, FixedOffset, NaiveDate, Utc};
use serde_json::json;
use std::collections::HashSet;
use uuid::Uuid;

pub fn group_local_now(offset_hours: i32) -> chrono::DateTime<FixedOffset> {
    let offset = FixedOffset::east_opt(offset_hours * 3600)
        .unwrap_or_else(|| FixedOffset::east_opt(8 * 3600).unwrap());
    Utc::now().with_timezone(&offset)
}

pub fn group_today_date(offset_hours: i32) -> (String, String) {
    let now_local = group_local_now(offset_hours);
    let today = now_local.format("%Y-%m-%d").to_string();
    let yesterday = (now_local - Duration::days(1)).format("%Y-%m-%d").to_string();
    (today, yesterday)
}

/// Shared plain summary for replies and safe Telegram validation fallbacks.
pub fn level_summary(settings: &crate::models::GroupSettings, points: i64) -> String {
    let progress = settings.point_level(points);
    let next = match progress.next_label {
        Some(label) => format!("距离下一级「{label}」还需 {} 积分", progress.points_to_next),
        None => "已达到最高等级".into(),
    };
    format!("当前积分：{points} | 等级：{}\n{next}", progress.label)
}

fn render_level_template(text: &str, settings: &crate::models::GroupSettings, points: i64) -> String {
    let progress = settings.point_level(points);
    text.replace("{rank}", &escape_html(&progress.label))
        .replace("{level}", &escape_html(&progress.label))
        .replace("{next_level}", &escape_html(progress.next_label.as_deref().unwrap_or("已满级")))
        .replace("{points_to_next}", &progress.points_to_next.to_string())
}

fn with_level_summary(text: &str, settings: &crate::models::GroupSettings, points: i64) -> String {
    // Always include the summary: existing/custom templates may omit points
    // and all rank placeholders. No data rewrite is needed for older groups.
    format!("{}\n\n🏅 {}", render_level_template(text, settings, points),
        escape_html(&level_summary(settings, points)))
}

#[cfg(test)]
mod level_render_tests {
    use super::*;

    #[test]
    fn custom_placeholders_and_legacy_templates_include_progress() {
        let settings = crate::models::GroupSettings::default();
        let text = render_level_template("{rank}|{level}|{next_level}|{points_to_next}", &settings, 100);
        assert_eq!(text, "青铜成员|青铜成员|白银活跃|200");
        assert_eq!(render_level_template("{next_level}|{points_to_next}", &settings, 5000), "已满级|0");
        let legacy = with_level_summary("签到完成", &settings, 99);
        assert!(legacy.contains("当前积分：99"));
        assert!(legacy.contains("等级：社群新人"));
        assert!(legacy.contains("还需 1 积分"));
    }
}

pub fn is_auto_sent_message(msg: &Message) -> bool {
    msg.via_bot.is_some()
        || msg.forward_origin.is_some()
        || msg.forward_from.is_some()
        || msg.forward_from_chat.is_some()
        || msg.sender_chat.is_some()
        || msg.is_automatic_forward
}

fn build_markup(
    mut rows: Vec<Vec<InlineKeyboardButton>>,
    custom: &[CustomButton],
) -> Option<InlineKeyboardMarkup> {
    for btn in custom {
        if btn.text.trim().is_empty() {
            continue;
        }
        if !btn.url.trim().is_empty() {
            rows.push(vec![InlineKeyboardButton {
                text: btn.text.clone(),
                url: Some(btn.url.trim().to_string()),
                callback_data: None,
                copy_text: None,
            }]);
        } else if !btn.callback_data.trim().is_empty() {
            rows.push(vec![InlineKeyboardButton {
                text: btn.text.clone(),
                url: None,
                callback_data: Some(btn.callback_data.trim().to_string()),
                copy_text: None,
            }]);
        }
    }
    if rows.is_empty() {
        None
    } else {
        Some(InlineKeyboardMarkup {
            inline_keyboard: rows,
        })
    }
}

async fn schedule_auto_delete(
    state: &AppState,
    bot_id: &str,
    chat_id: i64,
    message_id: i64,
    delay_secs: i64,
) {
    if delay_secs <= 0 || message_id <= 0 {
        return;
    }
    let now = Utc::now().timestamp();
    let job = ScheduledJob {
        id: Uuid::new_v4().to_string(),
        job_type: "delete_message".to_string(),
        payload_json: json!({
            "bot_id": bot_id,
            "chat_id": chat_id,
            "message_id": message_id,
        })
        .to_string(),
        run_at: now + delay_secs,
        status: "pending".to_string(),
        last_error: None,
        created_at: now,
    };
    let _ = state.storage.enqueue_job(&job).await;
}

// The database commit precedes Telegram delivery. Only retry a send on a
// definite Telegram validation rejection; retrying an uncertain network error
// could send two messages even though the first request actually succeeded.
async fn send_checkin_response(
    state: &AppState, bot: &BotRecord, group: &GroupRecord, tg: &TelegramClient,
    msg: &Message, text: &str, markup: Option<InlineKeyboardMarkup>,
    fallback: &str, delete_secs: i64, operation: &str,
) {
    let result = tg.send_message(group.tg_chat_id, text, Some("HTML"), markup,
        Some(msg.message_id), msg.message_thread_id).await;
    let result = match result {
        Ok(sent) => Ok(sent),
        Err(error) => {
            tracing::warn!(bot_id = %bot.id, group_id = %group.id, operation, error = %error,
                "Telegram failed to deliver check-in response");
            let invalid_payload = match &error {
                AppError::Telegram(description) => {
                    let s = description.to_ascii_lowercase();
                    s.starts_with("bad request:") && (s.contains("can't parse entities") || s.contains("cannot parse entities")
                        || s.contains("message text is empty")
                        || s.contains("button_url_invalid") || s.contains("button_data_invalid")
                        || s.contains("message to be replied not found")
                        || s.contains("replied message not found"))
                }
                _ => false,
            };
            if !invalid_payload { return; }
            // The rejected request was not sent. A plain text fallback without
            // buttons or a reply target remains valid when a template, button,
            // or the original message is invalid.
            tg.send_message(group.tg_chat_id, fallback, None, None, None, msg.message_thread_id).await
        }
    };
    match result {
        Ok(sent) => schedule_auto_delete(state, &bot.id, group.tg_chat_id, sent.message_id, delete_secs).await,
        Err(error) => tracing::warn!(bot_id = %bot.id, group_id = %group.id, operation, error = %error,
            "Telegram failed to deliver check-in fallback"),
    }
}

pub async fn grant_points(
    state: &AppState,
    group_id: &str,
    tg_user_id: i64,
    delta: i64,
    source: &str,
    remark: &str,
) -> AppResult<i64> {
    let now = Utc::now().timestamp();
    let ledger = PointsLedger {
        id: Uuid::new_v4().to_string(),
        group_id: group_id.to_string(),
        tg_user_id,
        delta,
        balance_after: 0, // computed and persisted atomically by the repository
        source: source.to_string(),
        remark: remark.to_string(),
        created_at: now,
    };
    state.storage.atomic_adjust_points(&ledger).await
}

pub async fn handle_checkin(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &mut GroupMember,
) -> AppResult<()> {
    if !group.settings.checkin_enabled {
        if let Err(error) = tg.send_message(group.tg_chat_id, "本群尚未开启签到，请联系群管理员。", None, None,
            Some(msg.message_id), msg.message_thread_id).await {
            tracing::warn!(bot_id = %bot.id, group_id = %group.id, error = %error,
                "Telegram failed to deliver disabled check-in notice");
        }
        return Ok(());
    }

    // Filter out auto-sent / forwarded / via_bot check-ins when enabled
    if group.settings.checkin_filter_auto_send && is_auto_sent_message(msg) {
        return Ok(());
    }

    let delete_secs = group.settings.checkin_auto_delete_secs;
    if delete_secs > 0 {
        schedule_auto_delete(state, &bot.id, group.tg_chat_id, msg.message_id, delete_secs).await;
    }

    let (today, yesterday) = group_today_date(group.settings.timezone_offset_hours);
    let now = Utc::now().timestamp();
    let base = group.settings.checkin_base_points.max(0);
    let result = state.storage.atomic_award_checkin(
        &CheckinRecord {
            id: Uuid::new_v4().to_string(),
            group_id: group.id.clone(),
            tg_user_id: sender.id,
            checkin_date: today.clone(),
            is_makeup: false,
            points_earned: base,
            created_at: now,
        },
        &today,
        &yesterday,
        group.settings.checkin_streak_bonus,
        group.settings.checkin_max_streak_bonus,
    ).await?;

    if result.is_none() {
        if let Some(current) = state.storage.get_member(&group.id, sender.id).await? {
            *member = current;
        }
        let text = group
            .settings
            .checkin_duplicate_template
            .replace("{user}", &sender.mention_html())
            .replace("{streak}", &member.checkin_streak.to_string())
            .replace("{total}", &member.total_checkins.to_string())
            .replace("{points}", &member.points.to_string())
            .replace("{date}", &today);
        let text = with_level_summary(&text, &group.settings, member.points);
        let kb = build_markup(vec![], &group.settings.checkin_duplicate_buttons);
        let fallback = format!("您今天已经签到。\n{}", level_summary(&group.settings, member.points));
        send_checkin_response(state, bot, group, tg, msg, &text, kb, &fallback, delete_secs, "duplicate").await;
        return Ok(());
    }

    let (current, earned) = result.expect("checked non-empty result");
    *member = current;
    let streak = member.checkin_streak;
    let streak_bonus = earned - base;

    let text = group
        .settings
        .checkin_success_template
        .replace("{user}", &sender.mention_html())
        .replace("{earned}", &earned.to_string())
        .replace("{base}", &base.to_string())
        .replace("{bonus}", &streak_bonus.to_string())
        .replace("{streak}", &streak.to_string())
        .replace("{total}", &member.total_checkins.to_string())
        .replace("{points}", &member.points.to_string())
        .replace("{date}", &today);
    let text = with_level_summary(&text, &group.settings, member.points);
    let kb = build_markup(vec![], &group.settings.checkin_success_buttons);

    let fallback = format!("签到成功，获得 {earned} 积分。\n{}", level_summary(&group.settings, member.points));
    send_checkin_response(state, bot, group, tg, msg, &text, kb, &fallback, delete_secs, "checkin").await;
    Ok(())
}

// --- Check-in Streak Leaderboard (with pagination & custom templates/buttons) ---

async fn render_checkin_rank_page(
    state: &AppState,
    group: &GroupRecord,
    page: i64,
) -> AppResult<(String, Option<InlineKeyboardMarkup>)> {
    let page_size = 10i64;
    let page = page.max(1);
    let offset = (page - 1) * page_size;
    let (members, total) = state
        .storage
        .top_checkin_streak_members(&group.id, page_size, offset)
        .await?;

    if total == 0 || members.is_empty() {
        let kb = build_markup(vec![], &group.settings.checkin_rank_empty_buttons);
        return Ok((group.settings.checkin_rank_empty_text.clone(), kb));
    }

    let total_page = ((total + page_size - 1) / page_size).max(1);
    let header = group
        .settings
        .checkin_rank_header
        .replace("{rank}", &format!(" Top {}", total.min(100)))
        .replace("{pageNumber}", &page.to_string())
        .replace("{totalPage}", &total_page.to_string())
        .replace("{group}", &escape_html(&group.title))
        .replace("{totalUsers}", &total.to_string());

    let mut lines = vec![header, String::new()];
    for (idx, m) in members.iter().enumerate() {
        let rank_num = offset + (idx as i64) + 1;
        let medal = match rank_num {
            1 => "🥇".to_string(),
            2 => "🥈".to_string(),
            3 => "🥉".to_string(),
            n => format!("{n}."),
        };
        let raw_name = format!("{} {}", m.first_name, m.last_name).trim().to_string();
        let display = if !raw_name.is_empty() {
            escape_html(&raw_name)
        } else if !m.username.is_empty() {
            format!("@{}", escape_html(&m.username))
        } else {
            escape_html(&group.settings.checkin_rank_unknown_user)
        };
        let row = group
            .settings
            .checkin_rank_row_template
            .replace("{index}", &rank_num.to_string())
            .replace("{medal}", &medal)
            .replace("{user}", &display)
            .replace("{streak}", &m.checkin_streak.to_string())
            .replace("{total}", &m.total_checkins.to_string())
            .replace("{points}", &m.points.to_string());
        lines.push(row);
    }

    let mut nav_rows = Vec::new();
    if total_page > 1 {
        let mut nav = Vec::new();
        if page > 1 {
            nav.push(InlineKeyboardButton {
                text: "⬅️ 上一页".to_string(),
                callback_data: Some(format!("checkin:rank:{}:{}", group.id, page - 1)),
                url: None,
                copy_text: None,
            });
        }
        if page < total_page {
            nav.push(InlineKeyboardButton {
                text: "➡️ 下一页".to_string(),
                callback_data: Some(format!("checkin:rank:{}:{}", group.id, page + 1)),
                url: None,
                copy_text: None,
            });
        }
        if !nav.is_empty() {
            nav_rows.push(nav);
        }
    }

    let kb = build_markup(nav_rows, &group.settings.checkin_rank_buttons);
    Ok((lines.join("\n"), kb))
}

pub async fn handle_checkin_rank(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
) -> AppResult<()> {
    if !group.settings.checkin_enabled {
        return Ok(());
    }
    let delete_secs = group.settings.checkin_rank_delete_secs;
    if delete_secs > 0 {
        schedule_auto_delete(state, &bot.id, group.tg_chat_id, msg.message_id, delete_secs).await;
    }

    let (text, kb) = render_checkin_rank_page(state, group, 1).await?;
    send_checkin_response(state, bot, group, tg, msg, &text, kb,
        "签到排行暂时无法显示，请稍后重试或联系管理员。", delete_secs, "rank").await;
    Ok(())
}

pub async fn handle_checkin_rank_page_callback(
    state: &AppState,
    tg: &TelegramClient,
    callback_id: &str,
    msg: Option<&Message>,
    group_id: &str,
    page: i64,
) -> AppResult<()> {
    let Some(group) = state.storage.get_group(group_id).await? else {
        let _ = tg.answer_callback_query(callback_id, Some("群组不存在"), true).await;
        return Ok(());
    };
    let (text, kb) = render_checkin_rank_page(state, &group, page).await?;
    if let Some(m) = msg {
        let _ = tg
            .edit_message_text(m.chat.id, m.message_id, &text, Some("HTML"), kb)
            .await;
    }
    let _ = tg.answer_callback_query(callback_id, None, false).await;
    Ok(())
}

// --- Check-in Calendar & Makeup ---

// Telegram limits callback_data to 64 UTF-8 bytes. UUIDs normally contain
// four hyphens; omitting them leaves room for the full Telegram user ID.
fn compact_callback_group(group_id: &str) -> String {
    Uuid::parse_str(group_id).map(|id| id.simple().to_string()).unwrap_or_else(|_| group_id.to_string())
}

pub(crate) fn expand_callback_group(group_id: &str) -> String {
    if group_id.len() == 32 {
        if let Ok(id) = Uuid::parse_str(group_id) { return id.hyphenated().to_string(); }
    }
    group_id.to_string()
}

fn makeup_list_callback(group_id: &str, user_id: i64) -> String {
    format!("cl:{}:{user_id}", compact_callback_group(group_id))
}

fn makeup_date_callback(group_id: &str, user_id: i64, date: &str) -> String {
    format!("cd:{}:{user_id}:{}", compact_callback_group(group_id), date.replace('-', ""))
}

#[cfg(test)]
mod calendar_callback_tests {
    use super::*;

    #[test]
    fn callback_payloads_fit_telegram_utf8_byte_limit_and_keep_full_ids() {
        let group = "12345678-1234-1234-1234-123456789abc";
        let uid = i64::MAX;
        let list = makeup_list_callback(group, uid);
        let date = makeup_date_callback(group, uid, "2026-12-06");
        assert!(list.len() <= 64);
        assert_eq!(date.len(), 64);
        assert!(list.ends_with(&uid.to_string()));
        assert!(date.ends_with(&format!("{uid}:20261206")));
        assert_eq!(expand_callback_group(&compact_callback_group(group)), group);
        assert_eq!(expand_callback_group(group), group); // old callback payloads
    }
}

fn compute_month_calendar(
    offset_hours: i32,
    records: &[CheckinRecord],
) -> (String, String, usize, Vec<String>) {
    let now_local = group_local_now(offset_hours);
    let year = now_local.year();
    let month = now_local.month();
    let today_day = now_local.day();
    let ym = format!("{year:04}-{month:02}");

    let signed_set: HashSet<String> = records.iter().map(|r| r.checkin_date.clone()).collect();
    let days_in_month = days_of_month(year, month);

    let mut grid = String::new();
    let mut missed_dates = Vec::new();
    for d in 1..=days_in_month {
        let date_str = format!("{ym}-{d:02}");
        let mark = if signed_set.contains(&date_str) {
            format!("✅{d:02}")
        } else if d < today_day {
            missed_dates.push(date_str);
            format!("❌{d:02}")
        } else if d == today_day {
            format!("📍{d:02}")
        } else {
            format!("⬜{d:02}")
        };
        grid.push_str(&mark);
        if d % 7 == 0 || d == days_in_month {
            grid.push('\n');
        } else {
            grid.push(' ');
        }
    }

    (ym, grid.trim_end().to_string(), signed_set.len(), missed_dates)
}

fn days_of_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_next = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    let first_curr = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    (first_next - first_curr).num_days() as u32
}

pub async fn handle_checkin_calendar(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &GroupMember,
) -> AppResult<()> {
    if !group.settings.checkin_enabled {
        return Ok(());
    }
    let delete_secs = group.settings.checkin_calendar_delete_secs;
    if delete_secs > 0 {
        schedule_auto_delete(state, &bot.id, group.tg_chat_id, msg.message_id, delete_secs).await;
    }

    let now_local = group_local_now(group.settings.timezone_offset_hours);
    let ym = now_local.format("%Y-%m").to_string();
    let records = state
        .storage
        .list_checkin_records_by_prefix(&group.id, sender.id, &ym)
        .await?;

    let (month_str, cal_grid, signed_cnt, missed_dates) =
        compute_month_calendar(group.settings.timezone_offset_hours, &records);

    let mut sys_rows = Vec::new();
    if !missed_dates.is_empty() {
        sys_rows.push(vec![InlineKeyboardButton {
            text: format!("📝 补签漏签日期（可补 {} 天）", missed_dates.len()),
            callback_data: Some(makeup_list_callback(&group.id, sender.id)),
            url: None,
            copy_text: None,
        }]);
    }
    let kb = build_markup(sys_rows, &group.settings.checkin_calendar_buttons);

    let text = if records.is_empty() {
        group.settings.checkin_calendar_empty_text.clone()
    } else {
        group
            .settings
            .checkin_calendar_template
            .replace("{user}", &sender.mention_html())
            .replace("{month}", &month_str)
            .replace("{calendar}", &cal_grid)
            .replace("{signedDays}", &signed_cnt.to_string())
            .replace("{missedDays}", &missed_dates.len().to_string())
            .replace("{streak}", &member.checkin_streak.to_string())
            .replace("{points}", &member.points.to_string())
    };

    let text = with_level_summary(&text, &group.settings, member.points);
    let fallback = format!("签到日历暂时无法显示，请稍后重试或联系管理员。\n{}", level_summary(&group.settings, member.points));
    send_checkin_response(state, bot, group, tg, msg, &text, kb,
        &fallback, delete_secs, "calendar").await;
    Ok(())
}

pub async fn handle_makeup_list_callback(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    callback_id: &str,
    from: &TgUser,
    msg: Option<&Message>,
    group_id: &str,
    owner_tg_id: i64,
) -> AppResult<()> {
    if from.id != owner_tg_id {
        let _ = tg
            .answer_callback_query(callback_id, Some("只能操作自己的签到日历哦"), true)
            .await;
        return Ok(());
    }
    let Some(group) = state.storage.get_group(group_id).await? else {
        return Ok(());
    };
    if group.bot_id != bot.id || msg.is_none_or(|m| m.chat.id != group.tg_chat_id) {
        let _ = tg.answer_callback_query(callback_id, Some("该操作只能在所属群组使用"), true).await;
        return Ok(());
    }
    let now_local = group_local_now(group.settings.timezone_offset_hours);
    let ym = now_local.format("%Y-%m").to_string();
    let records = state
        .storage
        .list_checkin_records_by_prefix(&group.id, from.id, &ym)
        .await?;
    let (month_str, _, _, missed_dates) =
        compute_month_calendar(group.settings.timezone_offset_hours, &records);

    if missed_dates.is_empty() {
        let _ = tg
            .answer_callback_query(
                callback_id,
                Some(&group.settings.checkin_makeup_no_dates_text),
                true,
            )
            .await;
        return Ok(());
    }

    let mut rows: Vec<Vec<InlineKeyboardButton>> = Vec::new();
    for chunk in missed_dates.chunks(4) {
        let row = chunk
            .iter()
            .map(|d| {
                let short = d.get(5..).unwrap_or(d);
                InlineKeyboardButton {
                    text: format!("📅 {short}"),
                    callback_data: Some(makeup_date_callback(&group.id, from.id, d)),
                    url: None,
                    copy_text: None,
                }
            })
            .collect();
        rows.push(row);
    }

    let kb = build_markup(rows, &group.settings.checkin_makeup_select_buttons);
    let text = group
        .settings
        .checkin_makeup_select_template
        .replace("{user}", &from.mention_html())
        .replace("{month}", &month_str)
        .replace("{missedDays}", &missed_dates.len().to_string());

    if let Some(m) = msg {
        let _ = tg
            .edit_message_text(m.chat.id, m.message_id, &text, Some("HTML"), kb)
            .await;
    }
    let _ = tg.answer_callback_query(callback_id, None, false).await;
    Ok(())
}

pub async fn handle_makeup_do_callback(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    callback_id: &str,
    from: &TgUser,
    msg: Option<&Message>,
    group_id: &str,
    owner_tg_id: i64,
    target_date: &str,
) -> AppResult<()> {
    if from.id != owner_tg_id {
        let _ = tg
            .answer_callback_query(callback_id, Some("只能补签自己的记录哦"), true)
            .await;
        return Ok(());
    }
    let Some(group) = state.storage.get_group(group_id).await? else {
        return Ok(());
    };
    if group.bot_id != bot.id || msg.is_none_or(|m| m.chat.id != group.tg_chat_id) {
        let _ = tg.answer_callback_query(callback_id, Some("该操作只能在所属群组使用"), true).await;
        return Ok(());
    }

    let now_local = group_local_now(group.settings.timezone_offset_hours);
    let ym = now_local.format("%Y-%m").to_string();
    let today_str = now_local.format("%Y-%m-%d").to_string();

    let valid_date = target_date.starts_with(&ym)
        && target_date < today_str.as_str()
        && NaiveDate::parse_from_str(target_date, "%Y-%m-%d").is_ok();

    if !valid_date {
        let _ = tg
            .answer_callback_query(
                callback_id,
                Some(&group.settings.checkin_makeup_invalid_date_text),
                true,
            )
            .await;
        return Ok(());
    }

    let now = Utc::now().timestamp();
    let earned = group.settings.checkin_base_points.max(0);
    let result = state
        .storage
        .atomic_award_checkin(&CheckinRecord {
            id: Uuid::new_v4().to_string(),
            group_id: group.id.clone(),
            tg_user_id: from.id,
            checkin_date: target_date.to_string(),
            is_makeup: true,
            points_earned: earned,
            created_at: now,
        }, &today_str, "", 0, 0)
        .await?;

    let Some((current, earned)) = result else {
        let _ = tg
            .answer_callback_query(
                callback_id,
                Some(&group.settings.checkin_makeup_invalid_date_text),
                true,
            )
            .await;
        return Ok(());
    };
    let new_bal = current.points;
    let new_streak = current.checkin_streak;

    let text = group
        .settings
        .checkin_makeup_success_template
        .replace("{user}", &from.mention_html())
        .replace("{date}", target_date)
        .replace("{earned}", &earned.to_string())
        .replace("{points}", &new_bal.to_string())
        .replace("{streak}", &new_streak.to_string());
    let text = with_level_summary(&text, &group.settings, new_bal);
    let kb = build_markup(vec![], &group.settings.checkin_makeup_success_buttons);

    if let Some(m) = msg {
        let _ = tg
            .edit_message_text(m.chat.id, m.message_id, &text, Some("HTML"), kb)
            .await;
    }
    let _ = tg
        .answer_callback_query(callback_id, Some("✅ 补签成功！"), false)
        .await;
    Ok(())
}

pub fn recompute_streak(desc_dates: &[String], today_str: &str) -> i64 {
    let date_set: HashSet<&str> = desc_dates.iter().map(|s| s.as_str()).collect();
    let Ok(today) = NaiveDate::parse_from_str(today_str, "%Y-%m-%d") else {
        return 1;
    };
    let mut cursor = if date_set.contains(today_str) {
        today
    } else {
        today - Duration::days(1)
    };
    let mut streak = 0i64;
    loop {
        let s = cursor.format("%Y-%m-%d").to_string();
        if date_set.contains(s.as_str()) {
            streak += 1;
            cursor -= Duration::days(1);
        } else {
            break;
        }
    }
    streak.max(1)
}

/// Match keywords in either text or media captions, independent of whether
/// ordinary message points are enabled. Commands are handled separately.
pub fn matches_keyword_reward(group: &GroupRecord, text: &str) -> bool {
    if !group.settings.keyword_points_enabled || group.settings.keyword_points_amount <= 0 {
        return false;
    }
    let lower = text.to_lowercase();
    group.settings.keyword_points_list.split(|c| c == ',' || c == '，')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .any(|kw| lower.contains(&kw))
}

pub async fn maybe_award_message_points(
    state: &AppState,
    group: &GroupRecord,
    member: &mut GroupMember,
    text: &str,
    message_id: i64,
    valid_ordinary_message: bool,
) -> AppResult<()> {
    let now = Utc::now().timestamp();
    let (today, _) = group_today_date(group.settings.timezone_offset_hours);
    let keyword_bonus = if matches_keyword_reward(group, text) {
        group.settings.keyword_points_amount
    } else { 0 };
    let base = if valid_ordinary_message && group.settings.msg_points_enabled {
        group.settings.msg_points_amount.max(0)
    } else { 0 };
    let (source, remark) = if keyword_bonus > 0 {
        ("keyword", "群内关键词晒单/打卡奖励")
    } else {
        ("message", "群内活跃发言")
    };
    let requested = base.checked_add(keyword_bonus)
        .ok_or_else(|| crate::error::AppError::BadRequest("积分奖励超出范围".into()))?;
    let entry = PointsLedger {
        id: format!("message:{}:{message_id}", group.id),
        group_id: group.id.clone(),
        tg_user_id: member.tg_user_id,
        delta: requested,
        balance_after: 0,
        source: source.into(),
        remark: remark.into(),
        created_at: now,
    };
    *member = state.storage.atomic_award_message_points(
        &entry, &today, group.settings.msg_points_cooldown_secs,
        group.settings.msg_points_daily_cap,
    ).await?;
    Ok(())
}

pub async fn handle_points_commands(
    state: &AppState,
    bot: &BotRecord,
    group: &GroupRecord,
    tg: &TelegramClient,
    msg: &Message,
    sender: &TgUser,
    member: &mut GroupMember,
    cmd: &str,
    _args: &str,
) -> AppResult<bool> {
    match cmd {
        "/checkin" | "/sign" => {
            handle_checkin(state, bot, group, tg, msg, sender, member).await?;
            Ok(true)
        }
        "/my" | "/me" | "/level" => {
            let text = format!(
                "👤 <b>个人社群名片</b>\n\n成员：{}\n段位：{}\n💰 积分余额：<b>{}</b>\n📅 累计签到：<b>{}</b> 次（连签 {} 天）\n💬 群内发言：<b>{}</b> 条\n⚠️ 警告记录：<b>{}</b> 次",
                sender.mention_html(),
                escape_html(&group.settings.point_level(member.points).label),
                member.points,
                member.total_checkins,
                member.checkin_streak,
                member.message_count,
                member.warns_count
            );
            let text = format!("{text}\n\n{}", escape_html(&level_summary(&group.settings, member.points)));
            let _ = tg
                .send_message(
                    group.tg_chat_id,
                    &text,
                    Some("HTML"),
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
            Ok(true)
        }
        "/top" | "/rank" => {
            let top = state.storage.top_members(&group.id, 10).await?;
            let mut lines = vec![format!(
                "🏆 <b>{} 积分排行榜 Top 10</b>\n",
                escape_html(&group.title)
            )];
            for (idx, m) in top.iter().enumerate() {
                let medal = match idx {
                    0 => "🥇",
                    1 => "🥈",
                    2 => "🥉",
                    _ => "•",
                };
                lines.push(format!(
                    "{medal} <b>{}</b> — <code>{}</code> 分 ({})",
                    escape_html(&m.display_name()),
                    m.points,
                    escape_html(&group.settings.point_level(m.points).label)
                ));
            }
            if top.is_empty() {
                lines.push("暂无排行数据，快发送 /checkin 领取首批积分！".to_string());
            }
            let _ = tg
                .send_message(
                    group.tg_chat_id,
                    &lines.join("\n"),
                    Some("HTML"),
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
            Ok(true)
        }
        "/invite" => {
            let link = if !bot.username.is_empty() {
                format!(
                    "https://t.me/{}?start=ref_{}_{}",
                    bot.username, group.id, sender.id
                )
            } else {
                "请先在后台同步机器人用户名".to_string()
            };
            let _ = tg
                .send_message(
                    group.tg_chat_id,
                    &format!(
                        "🔗 {} 你的专属邀请链接：\n<code>{}</code>\n\n好友点击链接并入群通过验证后，你将获得 <b>+{}</b> 积分奖励！",
                        sender.mention_html(),
                        link,
                        group.settings.referral_reward_points
                    ),
                    Some("HTML"),
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
            Ok(true)
        }
        _ => Ok(false),
    }
}
