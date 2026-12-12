pub mod engagement;
pub mod ai_reply;
pub mod levels;
pub mod level_content;
pub mod curfew;
pub mod admin_dm;
pub mod admin_group;
pub mod admin_feedback;
pub mod invite;
pub mod lottery;
pub mod service_feedback;
pub mod mall;
pub mod moderation;
pub mod pipeline;
pub mod points;
pub mod scheduler;
pub mod verify;

use crate::error::AppResult;
use crate::models::{BotRecord, GroupBotCommandConfig, GroupMember, GroupRecord, GroupSettings, ReferralLog};
use crate::state::AppState;
use crate::telegram::{BotCommand, Chat, Message, TelegramClient, Update, User as TgUser};
use crate::telegram::{InlineKeyboardButton, InlineKeyboardMarkup};
use chrono::Utc;
use uuid::Uuid;

pub fn default_bot_commands() -> Vec<BotCommand> {
    let mut commands = vec![
        BotCommand { command: "checkin".into(), description: "每日签到领取积分".into() },
        BotCommand { command: "my".into(), description: "查看我的积分与段位".into() },
        BotCommand { command: "level".into(), description: "查看我的积分等级和升级所需积分".into() },
        BotCommand { command: "top".into(), description: "查看本群积分排行榜".into() },
        BotCommand { command: "shop".into(), description: "打开群积分商城兑换奖品".into() },
        BotCommand { command: "myredemptions".into(), description: "私聊查询我的兑换凭证".into() },
        BotCommand { command: "hb".into(), description: "发积分红包 (/hb 总分 份数)".into() },
        BotCommand { command: "admin".into(), description: "私聊管理已授权的群组".into() },
        BotCommand { command: "addpoints".into(), description: "管理员回复群友消息加积分：/addpoints 50".into() },
        BotCommand { command: "removepoints".into(), description: "管理员回复群友消息扣积分：/removepoints 20".into() },
        BotCommand { command: "checkpoints".into(), description: "管理员回复群友消息查询积分".into() },
        BotCommand { command: "report".into(), description: "回复违规消息举报，可附加理由".into() },
        BotCommand { command: "hx".into(), description: "赞助商或管理员在开奖群核销中奖码".into() },
        BotCommand { command: "help".into(), description: "查看机器人指令说明".into() },
    ];
    for (command,description) in [
        ("sign","每日签到"),("me","查看我的积分"),("rank","查看积分排行"),("mall","打开积分商城"),("use","使用兑换码"),
        ("manage","管理员管理"),("settings","管理设置"),("panel","管理面板"),("redpacket","发送红包"),
        ("ban","封禁群成员"),("dban","删除消息并封禁"),("unban","解除封禁"),("kick","移出群成员"),
        ("mute","禁言群成员"),("unmute","解除禁言"),("warn","警告群成员"),("unwarn","减少警告"),
        ("resetwarn","清除警告"),("wl","添加风控白名单"),("unwl","移除风控白名单"),("info","查看成员信息"),
        ("mywins","查看中奖"),("prize","查看奖品"),("experience","提交服务体验报告"),("feedback","提交服务体验报告"),("invite","获取邀请链接"),
        ("invitelink","获取邀请链接"),("invitetop","邀请排行")
    ] { commands.push(BotCommand{command:command.into(),description:description.into()}); }
    commands
}

const PRIVATE_ONLY_COMMANDS: &[&str] = &[
    "admin", "myredemptions", "invite", "invitelink", "invitetop", "mywins",
    "experience", "feedback",
];
const DEFAULT_PUBLIC_GROUP_COMMANDS: &[&str] = &[
    "checkin", "sign", "my", "me", "level", "top", "rank", "shop", "mall", "hb", "use",
    "report", "help",
];

/// Commands offered in group chats. Private-only account and redemption
/// actions remain available in private chat but are not advertised in groups.
pub fn group_bot_command_catalog() -> Vec<BotCommand> {
    default_bot_commands()
        .into_iter()
        .filter(|command| !PRIVATE_ONLY_COMMANDS.contains(&command.command.as_str()))
        .collect()
}

pub fn private_bot_commands() -> Vec<BotCommand> {
    // Preserve the existing private-chat command menu while group scopes are
    // narrowed independently.
    default_bot_commands()
}

pub fn group_bot_command_visibility(config: &GroupBotCommandConfig, command: &str) -> &'static str {
    match config.visibility.get(command).map(String::as_str) {
        Some("members") => "members",
        Some("admins") => "admins",
        Some("hidden") => "hidden",
        _ if DEFAULT_PUBLIC_GROUP_COMMANDS.contains(&command) => "members",
        _ => "admins",
    }
}

pub fn validate_group_bot_command_visibility(config: &GroupBotCommandConfig) -> Result<(), String> {
    let catalog: std::collections::HashSet<String> = group_bot_command_catalog()
        .into_iter()
        .map(|command| command.command)
        .collect();
    for (command, visibility) in &config.visibility {
        if !catalog.contains(command) {
            return Err(format!("未知的群组机器人指令：{command}"));
        }
        if !matches!(visibility.as_str(), "members" | "admins" | "hidden") {
            return Err(format!("指令 /{command} 的可见范围无效"));
        }
    }
    Ok(())
}

pub fn group_bot_command_lists(config: &GroupBotCommandConfig) -> (Vec<BotCommand>, Vec<BotCommand>) {
    let mut members = Vec::new();
    let mut administrators = Vec::new();
    for command in group_bot_command_catalog() {
        match group_bot_command_visibility(config, &command.command) {
            "members" => {
                administrators.push(command.clone());
                members.push(command);
            }
            "admins" => administrators.push(command),
            _ => {}
        }
    }
    (members, administrators)
}

pub async fn sync_group_bot_commands(
    tg: &TelegramClient,
    chat_id: i64,
    config: &GroupBotCommandConfig,
) -> AppResult<()> {
    let (members, administrators) = group_bot_command_lists(config);
    tg.set_my_commands_scoped(&crate::telegram::BotCommandScope::Chat { chat_id }, &members).await?;
    tg.set_my_commands_scoped(
        &crate::telegram::BotCommandScope::ChatAdministrators { chat_id },
        &administrators,
    ).await?;
    Ok(())
}

pub async fn process_update(state: &AppState, bot: &BotRecord, update: Update) -> AppResult<()> {
    let tg = state.tg_client(bot)?;

    // 1. Callback query (Verification button / Lottery join)
    if let Some(cb) = update.callback_query {
        if let Some(data) = cb.data.as_deref() {
            if data == "lottery:preview" {
                tg.answer_callback_query(&cb.id, Some("这是预览，不会报名或扣除积分。"), true).await?;
            } else if let Some(id) = data.strip_prefix("ares:") {
                admin_feedback::handle_callback(state,bot,&tg,&cb,id).await?;
            } else if data == "anonymous:checkin" {
                handle_anonymous_checkin_callback(state, bot, &tg, &cb).await?;
            } else if let Some(group_id) = data.strip_prefix("invite:group:") {
                invite::handle_private_invite_callback(state, bot, &tg, &cb, group_id).await?;
            } else if data.starts_with("adm:") {
                admin_dm::handle_admin_callback(state, bot, &tg, &cb).await?;
            } else if let Some(rest) = data.strip_prefix("verify:") {
                let parts: Vec<&str> = rest.splitn(2, ':').collect();
                if parts.len() == 2 {
                    verify::handle_verify_callback(
                        state, bot, &tg, &cb.id, &cb.from, parts[0], parts[1],
                    )
                    .await?;
                }
            } else if data.starts_with("feedback:") {
                service_feedback::handle_callback(state,bot,&tg,&cb,data).await?;
            } else if let Some(lid) = data.strip_prefix("lottery:join:") {
                let valid=state.storage.get_lottery(lid).await?.is_some_and(|lottery|
                    lottery.bot_id==bot.id && cb.message.as_ref().is_some_and(|msg|msg.chat.id==lottery.tg_chat_id));
                if valid && !cb.from.is_bot {
                    lottery::handle_lottery_join(state, &tg, &cb.id, &cb.from, lid).await?;
                } else {
                    tg.answer_callback_query(&cb.id,Some("请在活动所属群组内参与抽奖"),true).await?;
                }
            } else if let Some(item_id) = data.strip_prefix("mall:redeem:") {
                mall::handle_mall_redeem(state, &tg, &bot.id, &cb.id, &cb.from, item_id).await?;
            } else if let Some(rest) = data.strip_prefix("joinreq:") {
                let parts: Vec<&str> = rest.splitn(3, ':').collect();
                if parts.len() == 3 {
                    if let (Ok(cid), Ok(uid)) = (parts[1].parse::<i64>(), parts[2].parse::<i64>()) {
                        invite::handle_join_request_callback(
                            &tg,
                            &cb.id,
                            &cb.from,
                            cb.message.as_ref(),
                            parts[0],
                            cid,
                            uid,
                        )
                        .await?;
                    }
                }
            } else if let Some(pid) = data.strip_prefix("hb:claim:") {
                engagement::handle_claim_red_packet(state, &tg, &cb.id, &cb.from, pid).await?;
            } else if let Some(rest) = data.strip_prefix("drop:claim:") {
                let parts: Vec<&str> = rest.splitn(3, ':').collect();
                if parts.len() == 3 {
                    if let Ok(amt) = parts[1].parse::<i64>() {
                        engagement::handle_claim_random_drop(
                            state,
                            &tg,
                            &cb.id,
                            &cb.from,
                            cb.message.as_ref(),
                            parts[0],
                            amt,
                            parts[2],
                        )
                        .await?;
                    }
                }
            } else if let Some(rest) = data.strip_prefix("checkin:rank:") {
                if let Some((gid, page_str)) = rest.rsplit_once(':') {
                    let page = page_str.parse::<i64>().unwrap_or(1);
                    points::handle_checkin_rank_page_callback(
                        state,
                        &tg,
                        &cb.id,
                        cb.message.as_ref(),
                        gid,
                        page,
                    )
                    .await?;
                }
            } else if let Some(rest) = data.strip_prefix("cl:").or_else(|| data.strip_prefix("checkin:makeup_list:")) {
                if let Some((gid, uid_str)) = rest.rsplit_once(':') {
                    if let Ok(uid) = uid_str.parse::<i64>() {
                        let group_id = points::expand_callback_group(gid);
                        points::handle_makeup_list_callback(
                            state,
                            bot,
                            &tg,
                            &cb.id,
                            &cb.from,
                            cb.message.as_ref(),
                            &group_id,
                            uid,
                        )
                        .await?;
                    }
                }
            } else if let Some(rest) = data.strip_prefix("cd:").or_else(|| data.strip_prefix("checkin:makeup_do:")) {
                let parts: Vec<&str> = rest.splitn(3, ':').collect();
                if parts.len() == 3 {
                    if let Ok(uid) = parts[1].parse::<i64>() {
                        let group_id = points::expand_callback_group(parts[0]);
                        let date = chrono::NaiveDate::parse_from_str(parts[2], "%Y%m%d")
                            .or_else(|_| chrono::NaiveDate::parse_from_str(parts[2], "%Y-%m-%d"))
                            .map(|date| date.format("%Y-%m-%d").to_string());
                        let Ok(date) = date else { return Ok(()); };
                        points::handle_makeup_do_callback(
                            state,
                            bot,
                            &tg,
                            &cb.id,
                            &cb.from,
                            cb.message.as_ref(),
                            &group_id,
                            uid,
                            &date,
                        )
                        .await?;
                    }
                }
            }
        }
        return Ok(());
    }

    // 2. The bot's own membership changes when added, promoted, removed or banned.
    if let Some(mcm) = update.my_chat_member {
        if mcm.chat.chat_type != "private"
            && (bot.tg_bot_id == 0 || mcm.new_chat_member.user.id == bot.tg_bot_id)
        {
            if let Some(active) = bot_membership(&mcm.new_chat_member) {
                sync_group_membership(state, bot, &mcm.chat, active).await?;
            }
        }
        return Ok(());
    }

    // 2b. Incoming Chat Join Request (M6-06)
    if let Some(cjr) = update.chat_join_request {
        invite::handle_chat_join_request(state, bot, &tg, &cjr).await?;
        return Ok(());
    }

    // Edited content must be checked as well, without awarding activity twice.
    if let Some(msg) = update.edited_message.as_ref() {
        if matches!(msg.chat.chat_type.as_str(), "group" | "supergroup") && msg.sender_chat.is_none() {
            if let Some(sender) = msg.from.as_ref().filter(|sender| !sender.is_bot) {
                let group = ensure_group(state, bot, &msg.chat).await?;
                if group.is_active && !group.settings.removed_from_management && group.settings.level_content_permissions.enabled {
                    let member = ensure_member(state, &group.id, sender).await?;
                    let _ = level_content::enforce(state, &group, &tg, msg, sender, &member).await?;
                }
            }
        }
        return Ok(());
    }

    // 3. Message handling
    if let Some(mut msg) = update.message {
        // Ephemeral message IDs can be reused. Telegram update IDs are stable
        // across retries and unique per bot, so preserve them for accounting.
        msg.extra.insert("__tagebot_update_id".into(),serde_json::json!(update.update_id));
        // Telegram sends a service message on both sides of a basic-group to
        // supergroup migration. Preserve the internal group ID and settings.
        if matches!(msg.chat.chat_type.as_str(), "group" | "supergroup") {
            if let Some(new_chat_id) = msg.migrate_to_chat_id {
                if msg.chat.id < 0 && new_chat_id < 0 && msg.chat.id != new_chat_id {
                    state.storage.migrate_group_chat(&bot.id, msg.chat.id, new_chat_id, Utc::now().timestamp()).await?;
                    let mut new_chat = msg.chat.clone();
                    new_chat.id = new_chat_id;
                    new_chat.chat_type = "supergroup".into();
                    // The old-side service message lacks the new chat's full
                    // metadata. Do not overwrite a newer new-side update.
                    if state.storage.get_group_by_chat(&bot.id, new_chat_id).await?.is_none() {
                        ensure_group(state, bot, &new_chat).await?;
                    }
                }
                return Ok(());
            }
            if let Some(old_chat_id) = msg.migrate_from_chat_id {
                if old_chat_id < 0 && msg.chat.id < 0 && old_chat_id != msg.chat.id {
                    state.storage.migrate_group_chat(&bot.id, old_chat_id, msg.chat.id, Utc::now().timestamp()).await?;
                    ensure_group(state, bot, &msg.chat).await?;
                }
                return Ok(());
            }
        }
        if msg.chat.chat_type == "private" {
            handle_private_message(state, bot, &tg, &msg).await?;
        } else {
            handle_group_message(state, bot, &tg, &msg).await?;
        }
    }

    Ok(())
}

fn bot_membership(member: &crate::telegram::ChatMember) -> Option<bool> {
    match member.status.as_str() {
        "creator" | "administrator" | "member" => Some(true),
        "left" | "kicked" => Some(false),
        "restricted" => member.is_member,
        _ => None,
    }
}

async fn handle_private_message(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    msg: &Message,
) -> AppResult<()> {
    let Some(sender) = &msg.from else { return Ok(()) };
    let text = msg.text.as_deref().unwrap_or("").trim();
    if service_feedback::handle_private_message(state,bot,tg,msg,sender).await? {return Ok(());}

    let parsed = admin_group::parse_group_command(text, &bot.username);
    if text.starts_with('/') && matches!(parsed, admin_group::ParsedGroupCommand::OtherBot) {
        return Ok(());
    }
    let invite_request = matches!(text, "邀请" | "邀请链接" | "专属邀请" | "invite")
        || matches!(&parsed, admin_group::ParsedGroupCommand::Command { command, .. } if command == "/invite" || command == "/invitelink");
    if invite_request {
        invite::handle_private_invite_request(state, bot, tg, sender).await?;
        return Ok(());
    }
    if let admin_group::ParsedGroupCommand::Command { ref command, .. } = parsed {
        if command == "/admin" || command == "/manage" {
            if !sender.is_bot && msg.sender_chat.is_none() && msg.chat.id == sender.id {
                admin_dm::show_admin_groups(state, bot, tg, sender).await?;
            }
            return Ok(());
        }
    }

    if text == "/myredemptions" {
        mall::handle_my_redemptions(state, bot, tg, sender).await?;
        return Ok(());
    }

    if text == "中奖码" || text == "我的中奖" || text == "中奖" || matches!(&parsed,admin_group::ParsedGroupCommand::Command{command,..} if command=="/mywins"||command=="/prize") {
        lottery::handle_my_wins_dm(state,&bot.id,tg,sender).await?;
        return Ok(());
    }
    if let admin_group::ParsedGroupCommand::Command{command,args}= &parsed {
        if command=="/verifywin" {
            let _=lottery::handle_sponsor_verify_win_dm(state,&bot.id,tg,sender,args).await?;
            return Ok(());
        }
        if command=="/use" {
            let verify_args:Vec<_>=args.split_whitespace().collect();
            if verify_args.len()==2 && verify_args[0].parse::<i64>().is_ok() {
                let _=lottery::handle_sponsor_verify_win_dm(state,&bot.id,tg,sender,args).await?;
                return Ok(());
            }
            mall::handle_use_code_command(state,None,tg,msg,sender,args).await?;
            return Ok(());
        }
    }

    if let Some(payload) = text.strip_prefix("/start") {
        let param = payload.trim();
        if let Some(ref_part) = param.strip_prefix("ref_") {
            // Format: ref_<group_id>_<referrer_tg_id>
            if let Some((group_id, ref_id_str)) = ref_part.rsplit_once('_') {
                if let Ok(referrer_id) = ref_id_str.parse::<i64>() {
                    if referrer_id != sender.id {
                        let _ = state
                            .storage
                            .upsert_referral(&ReferralLog {
                                id: Uuid::new_v4().to_string(),
                                group_id: group_id.to_string(),
                                referrer_tg_id: referrer_id,
                                invitee_tg_id: sender.id,
                                reward_points: 0,
                                status: "pending".to_string(),
                                created_at: Utc::now().timestamp(),
                            })
                            .await;
                        let _ = tg
                            .send_message(
                                msg.chat.id,
                                "🎉 已记录你的邀请关系！请加入对应群组并完成入群验证，邀请人将自动获得积分奖励。",
                                None,
                                None,
                                None,
                                None,
                            )
                            .await;
                        return Ok(());
                    }
                }
            }
        }

        let welcome = format!(
            "👋 你好 {}！我是 <b>{}</b>（TegetBot 社群运营管理机器人）。\n\n将我添加到群组并授予管理员权限，即可开启：\n• 🛡 入群人机验证与防刷风控\n• 📅 每日签到、活跃积分与排行榜\n• 🔗 邀请裂变奖励\n• 🎁 群内互动抽奖\n• 🔗 私聊发送「邀请」获取你的专属链接\n• ⚙️ 管理员私聊发送 <code>/admin</code> 管理群组",
            sender.mention_html(),
            bot.name
        );
        let _ = tg
            .send_message(msg.chat.id, &welcome, Some("HTML"), None, None, None)
            .await;
    }
    Ok(())
}

async fn handle_group_message(
    state: &AppState,
    bot: &BotRecord,
    tg: &TelegramClient,
    msg: &Message,
) -> AppResult<()> {
    let group = ensure_group(state, bot, &msg.chat).await?;
    if !group.is_active || group.settings.removed_from_management {
        return Ok(());
    }

    // Public activity cards such as red packets must remain visible to the
    // group. Other command feedback is addressed only to the initiating user.
    let text=msg.text.as_deref().unwrap_or("").trim();
    let parsed_for_privacy=admin_group::parse_group_message_command(msg,&bot.username);
    let group_redeem_args=lottery::parse_group_redeem_request(msg,bot);
    // Only commands handled by this bot are cleaned up. Never delete messages
    // addressed to another bot or ordinary conversation.
    let cleanup_command = match &parsed_for_privacy {
        admin_group::ParsedGroupCommand::Command { command, .. } => text.starts_with('/') || !text.starts_with('@')
            || default_bot_commands().iter().any(|item|format!("/{}",item.command)==*command) || command=="/checkpoints",
        _ => false,
    } || group_redeem_args.is_some();
    if cleanup_command
        && (msg.from.as_ref().is_some_and(|user| !user.is_bot && user.id > 0 && msg.sender_chat.is_none())
            || admin_group::is_anonymous_group_admin_message(msg)) {
        if let Err(error) = scheduler::schedule_command_deletion(state, bot, msg).await {
            tracing::warn!(group_id=%group.id, error=%error, "Could not schedule command deletion");
        }
    }
    let public_activity=matches!(&parsed_for_privacy,admin_group::ParsedGroupCommand::Command{command,..} if matches!(command.as_str(),"/hb"|"/redpacket"|"/my"|"/me"|"/level"|"/top"|"/rank"));
    let admin_command=matches!(&parsed_for_privacy,admin_group::ParsedGroupCommand::Command{command,..} if matches!(command.as_str(),"/checkpoints"|"/addpoints"|"/removepoints"|"/ban"|"/dban"|"/unban"|"/kick"|"/mute"|"/unmute"|"/warn"|"/unwarn"|"/resetwarn"|"/wl"|"/unwl"|"/info"|"/admin"|"/manage"));
    let configured_admin=[&group.settings.curfew.start_command,&group.settings.curfew.end_command,&group.settings.level_content_permissions.whitelist_add_command,&group.settings.level_content_permissions.whitelist_remove_command].iter().any(|command|!command.is_empty() && (text.eq_ignore_ascii_case(command) || (!bot.username.is_empty() && text.eq_ignore_ascii_case(&format!("@{} {}",bot.username.trim_start_matches('@'),command)))));
    let recipient=msg.from.as_ref().filter(|u|!u.is_bot && u.id>0 && msg.sender_chat.is_none());
    let addressed_command=text.starts_with('@') && matches!(&parsed_for_privacy,admin_group::ParsedGroupCommand::Command{..});
    let private_tg=recipient.filter(|_|!public_activity && (text.starts_with('/') || addressed_command || admin_command || configured_admin)).map(|u|tg.with_ephemeral_message(group.tg_chat_id,u.id,msg));
    let tg=private_tg.as_ref().unwrap_or(tg);

    // 1. Handle new_chat_members -> Anti-Raid + M1-02 Nickname Filter + M1-03 Join Verification
    if let Some(new_members) = &msg.new_chat_members {
        // Bots do not participate in human onboarding, nickname moderation or
        // raid counters (this service message can contain this bot itself).
        if !new_members.iter().any(|member| !member.is_bot) {
            return Ok(());
        }
        if group.settings.delete_join_service_msg {
            let _ = tg.delete_message(group.tg_chat_id, msg.message_id).await;
        }
        let now = Utc::now().timestamp();
        let under_raid = pipeline::record_join_and_check_raid(
            group.tg_chat_id,
            group.settings.anti_raid_threshold,
            now,
        );
        for u in new_members {
            if u.is_bot { continue; }
            // M1-02: Nickname filter runs BEFORE verification; aborts if intercepted
            if pipeline::run_nickname_filter(&group, tg, u).await? {
                continue;
            }
            let member = ensure_member(state, &group.id, u).await?;
            if under_raid {
                // Anti-Raid silent degradation: mute without sending public verify spam
                if group.settings.verify_enabled && !u.is_bot && !member.is_whitelisted {
                    let _ = tg
                        .restrict_chat_member(group.tg_chat_id, u.id, false, Some(now + 300))
                        .await;
                }
                continue;
            }
            verify::start_join_verification(state, bot, &group, tg, u, &member).await?;
        }
        return Ok(());
    }

    if msg.sender_chat.is_some() {
        if let Some(code)=group_redeem_args.as_deref() {
            lottery::handle_sponsor_verify_win_group(state,&bot.id,tg,&group,msg,None,code).await?;
            return Ok(());
        }
        if curfew::handle_command(state,bot,&group,tg,msg,None,true).await? { return Ok(()); }
        if level_content::handle_whitelist(state,bot,&group,tg,msg,None,true).await? { return Ok(()); }
        return handle_anonymous_group_message(state, bot, &group, tg, msg).await;
    }
    let Some(sender) = &msg.from else {
        return Ok(());
    };
    if sender.is_bot {
        return Ok(());
    }

    if let Some(code)=group_redeem_args.as_deref() {
        lottery::handle_sponsor_verify_win_group(state,&bot.id,tg,&group,msg,Some(sender),code).await?;
        return Ok(());
    }

    if curfew::handle_command(state,bot,&group,tg,msg,Some(sender),false).await? { return Ok(()); }
    if level_content::handle_whitelist(state,bot,&group,tg,msg,Some(sender),false).await? { return Ok(()); }
    let mut member = ensure_member(state, &group.id, sender).await?;

    if level_content::enforce(state, &group, tg, msg, sender, &member).await? { return Ok(()); }

    // === 8-Stage Message Processing Middleware Pipeline (PRD 1.2) ===
    // Stage 2: AntiFloodMiddleware (M2-12)
    if pipeline::run_anti_flood_middleware(state, &group, tg, msg, sender, &mut member).await? {
        return Ok(());
    }
    // Stage 3: ForceSubMiddleware (M2-05)
    if pipeline::run_force_sub_middleware(state, bot, &group, tg, msg, sender, &member).await? {
        return Ok(());
    }
    // Stage 4: ContentFilterMiddleware (M2-06 Language Whitelist)
    if pipeline::run_lang_whitelist_middleware(state, &group, tg, msg, sender, &mut member).await? {
        return Ok(());
    }
    // Stage 5: AutoRuleEngine (M3 Link/Forward/Keyword/Regex Filters)
    if moderation::check_message_filters(state, &group, tg, msg, sender, &mut member).await? {
        return Ok(());
    }

    let text = msg.text.as_deref().unwrap_or("").trim();

    // Activity enrollment uses exact commands and the same eligibility/atomic
    // debit as its button. Never also reward or charge the triggering message.
    if lottery::handle_join_command(state, bot, &group, tg, msg, sender).await? { return Ok(()); }

    if let Some(reason) = pipeline::report_reason(text, &group.settings.report.command, &bot.username) {
        pipeline::handle_report_command(state,&group,tg,msg,sender,reason).await?;
        return Ok(());
    }

    // 3. Check-in / Streak Leaderboard / Calendar custom text commands
    if group.settings.checkin_enabled {
        let kw = group.settings.checkin_keyword.trim();
        let rank_cmd = group.settings.checkin_rank_command.trim();
        let cal_cmd = group.settings.checkin_calendar_command.trim();

        if !kw.is_empty() && text == kw {
            points::handle_checkin(state, bot, &group, tg, msg, sender, &mut member).await?;
            return Ok(());
        }
        if !rank_cmd.is_empty() && text == rank_cmd {
            points::handle_checkin_rank(state, bot, &group, tg, msg).await?;
            return Ok(());
        }
        if !cal_cmd.is_empty() && text == cal_cmd {
            points::handle_checkin_calendar(state, bot, &group, tg, msg, sender, &member).await?;
            return Ok(());
        }
    }

    // 3b. Group Lottery Query Command (default: `抽奖`)
    let lottery_q = group.settings.lottery.query_command.trim();
    if !lottery_q.is_empty() && text == lottery_q {
        lottery::handle_group_lottery_query(state, bot, &group, tg, msg).await?;
        return Ok(());
    }

    if ai_reply::handle(state,bot,&group,msg,Some(sender)).await? { return Ok(()); }

    // Accept commands addressed to this bot, but never execute commands
    // explicitly addressed to another bot in the same group.
    let parsed = admin_group::parse_group_message_command(msg, &bot.username);
    let is_report = text == "@admin" || text.starts_with("@admin ");
    if matches!(&parsed, admin_group::ParsedGroupCommand::OtherBot) && !is_report {
        return Ok(());
    }
    if let admin_group::ParsedGroupCommand::Command { command: cmd, args } = parsed {
        let args = args.as_str();

        if admin_group::handle_query_points(state, bot, &group, tg, msg, Some(sender), &cmd, args).await? { return Ok(()); }

        if admin_group::handle_admin_points(state, bot, &group, tg, msg, sender, &cmd, args).await? {
            return Ok(());
        }

        if cmd == "/admin" || cmd == "/manage" {
            let _ = tg.send_message(group.tg_chat_id,
                "⚙️ 请私聊此机器人发送 /admin，选择有权限管理的群组。",
                None, None, Some(msg.message_id), msg.message_thread_id).await;
            return Ok(());
        }

        if cmd == "/settings" || cmd == "/panel" {
            let panel_url = if !state.public_url.trim().is_empty() {
                state.public_url.clone()
            } else {
                "请在后台配置 PUBLIC_URL".to_string()
            };
            let _ = tg
                .send_message(
                    group.tg_chat_id,
                    &format!("⚙️ <b>TegetBot Web 管理后台</b>\n点击访问：{}", panel_url),
                    Some("HTML"),
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
            return Ok(());
        }
        if cmd == "/hb" || cmd == "/redpacket" {
            engagement::handle_create_red_packet(state, bot, &group, tg, msg, sender, &member, args).await?;
            return Ok(());
        }
        if cmd == "/report" {
            pipeline::handle_report_command(state, &group, tg, msg, sender, args).await?;
            return Ok(());
        }
        if cmd == "/shop" || cmd == "/mall" {
            mall::handle_shop_command(state, &group, tg, msg).await?;
            return Ok(());
        }
        if cmd == "/use" {
            mall::handle_use_code_command(state, Some(&group), tg, msg, sender, args).await?;
            return Ok(());
        }
        if cmd == "/help" {
            let help_text = "📖 <b>TegetBot 群管与运营指令</b>\n\n\
                <b>群友功能：</b>\n\
                • <code>/checkin</code> 或发送「签到」— 每日签到领积分\n\
                • <code>/my</code> — 查看个人积分、连签与段位\n\
                • <code>/level</code> — 查看本群积分等级及距离下一级所需积分\n\
                • <code>/top</code> — 查看本群积分排行榜\n\
                • <code>/shop</code> — 打开积分商城兑换商品与核销码\n\
                • 私聊机器人发送「邀请」或 <code>/invite</code> — 获取专属邀请链接和邀请统计\n\n\
                • 回复违规消息发送 <code>/report 理由</code> — 举报，可不填理由；也支持后台设置的中文口令\n\n\
                <b>管理员指令（回复目标消息使用）：</b>\n\
                • <code>/warn [原因]</code> — 警告并触发阶梯处罚\n\
                • <code>/mute [分钟]</code> / <code>/unmute</code> — 禁言/解禁\n\
                • <code>/kick</code> / <code>/ban</code> / <code>/unban</code> — 踢出/封禁/解封\n\
                • <code>/wl</code> / <code>/unwl</code> — 加入/移出白名单\n\
                • <code>/addpoints 50</code> / <code>/removepoints 20</code> — 回复群友消息调整积分\n\
                • 回复群友消息发送 <code>查积分</code> 或 <code>/checkpoints</code> — 查询其积分\n\
                • 回复群友消息发送 <code>加积分 50</code> / <code>扣积分 20</code>（仅群管理员可用）\n\
                • <code>/addpoints 用户ID 50</code> — 按用户 ID 调整积分\n\
                • <code>/ban@机器人用户名</code> 或 <code>@机器人用户名 ban</code> — 指定机器人执行\n\
                • 回复成员并发送 <code>@机器人用户名 加积分 50</code> 或 <code>@机器人用户名 禁言 10m</code>\n\
                • 私聊机器人发送 <code>/admin</code> — 查看和配置有权限的群组\n\
                • <code>/use &lt;核销码&gt;</code> — 核销群友商城兑换码\n\
                • 回复本机器人在开奖群的消息并发送 <code>核销 1234</code>，或发送 <code>/hx 1234</code> — 核销中奖奖品";
            let _ = tg
                .send_message(
                    group.tg_chat_id,
                    help_text,
                    Some("HTML"),
                    None,
                    Some(msg.message_id),
                    msg.message_thread_id,
                )
                .await;
            return Ok(());
        }

        if moderation::handle_admin_command(state, &group, tg, msg, sender, &cmd, args).await? {
            return Ok(());
        }
        if points::handle_points_commands(
            state,
            bot,
            &group,
            tg,
            msg,
            sender,
            &mut member,
            &cmd,
            args,
        )
        .await?
        {
            return Ok(());
        }
        return Ok(());
    }

    // A malformed or foreign bot slash command is not this bot's command.
    if text.starts_with('/') {
        return Ok(());
    }

    // Stage 7: AutoReplyEngine (M3-03)
    if text == "@admin" || text.starts_with("@admin ") {
        pipeline::handle_report_command(state, &group, tg, msg, sender, text.trim_start_matches("@admin").trim()).await?;
        return Ok(());
    }
    let _ = pipeline::run_auto_reply_engine(state, bot, &group, tg, msg, sender).await?;

    // Stage 8: EngagementPipeline (M2-10 Chat Cost -> M2-01 Valid Message -> M2-08 Streak -> Points -> M2-07 Random Drop)
    if engagement::check_and_charge_chat_cost(state, &group, tg, msg, sender, &mut member).await? {
        return Ok(());
    }
    let ordinary_valid = pipeline::is_valid_message(msg, &group.settings.valid_message);
    let reward_text = msg.text.as_deref().or(msg.caption.as_deref()).unwrap_or("").trim();
    // A configured one-character keyword must be usable even when ordinary
    // messages require more characters. Preserve all other valid-message
    // restrictions (e.g. forwarded messages and emoji-only messages).
    let keyword_valid = if points::matches_keyword_reward(&group, reward_text) {
        let mut keyword_policy = group.settings.valid_message.clone();
        keyword_policy.min_chars = 1;
        pipeline::is_valid_message(msg, &keyword_policy)
    } else { false };
    if ordinary_valid || keyword_valid {
        if ordinary_valid {
            let _ = engagement::update_speech_streak(state, &group, tg, sender, msg.message_thread_id).await;
        }
        points::maybe_award_message_points(state, &group, &mut member, reward_text, msg.message_id, ordinary_valid).await?;
        if ordinary_valid {
            let _ = engagement::maybe_trigger_random_drop(&group, tg, msg.message_thread_id).await;
        }
    }
    Ok(())
}

/// Anonymous supergroup administrators have no attributable `from` user.
/// Only their own supergroup identity is accepted; linked channels and
/// forwarded messages cannot issue privileged commands.
async fn handle_anonymous_group_message(
    state: &AppState, bot: &BotRecord, group: &GroupRecord, tg: &TelegramClient, msg: &Message,
) -> AppResult<()> {
    if !admin_group::is_anonymous_group_admin_message(msg) { return Ok(()); }
    let text = msg.text.as_deref().unwrap_or("").trim();
    if let Some(code)=lottery::parse_group_redeem_request(msg,bot) {
        lottery::handle_sponsor_verify_win_group(state,&bot.id,tg,group,msg,None,&code).await?;
        return Ok(());
    }
    if pipeline::report_reason(text,&group.settings.report.command,&bot.username).is_some() {
        admin_feedback::send_result(tg,group,msg,"举报需要识别举报人，请切换个人身份后重试。").await;
        return Ok(());
    }
    let parsed = admin_group::parse_group_message_command(msg, &bot.username);
    if matches!(parsed, admin_group::ParsedGroupCommand::OtherBot) { return Ok(()); }
    if let admin_group::ParsedGroupCommand::Command { command, args } = &parsed {
        if admin_group::handle_query_points(state,bot,group,tg,msg,None,command,args).await? { return Ok(()); }
        if admin_group::handle_anonymous_points(state, bot, group, tg, msg, command, args).await? { return Ok(()); }
        if moderation::handle_anonymous_admin_command(state,group,tg,msg,command,args).await? {return Ok(());}
        if command=="/use" {
            if let Some(sender)=msg.from.as_ref() {mall::handle_use_code_command(state,Some(group),tg,msg,sender,args).await?;}
            return Ok(());
        }
    }
    let is_checkin = (!group.settings.checkin_keyword.is_empty() && text == group.settings.checkin_keyword)
        || matches!(&parsed, admin_group::ParsedGroupCommand::Command { command, .. } if command == "/checkin" || command == "/sign");
    if is_checkin {
        let (message, markup) = if group.settings.checkin_enabled {
            ("你正在以匿名管理员身份发言，机器人无法从消息识别你的个人账号。点击下方按钮后，将以点击者的个人账号签到。",
             Some(InlineKeyboardMarkup { inline_keyboard: vec![vec![InlineKeyboardButton {
                 text: "以个人账号签到".into(), callback_data: Some("anonymous:checkin".into()), url: None, copy_text: None,
             }]] }))
        } else { ("本群尚未开启签到，请联系群管理员。", None) };
        if let Err(error) = tg.send_message(group.tg_chat_id, message, None, markup, Some(msg.message_id), msg.message_thread_id).await {
            tracing::warn!(group_id=%group.id,error=%error,"Failed to deliver anonymous check-in prompt");
        }
        return Ok(());
    }
    if group.settings.checkin_enabled && text == group.settings.checkin_rank_command && !text.is_empty() {
        return points::handle_checkin_rank(state, bot, group, tg, msg).await;
    }
    if matches!(&parsed, admin_group::ParsedGroupCommand::Command { command, .. } if matches!(command.as_str(), "/my" | "/me" | "/level"))
        || (!group.settings.checkin_calendar_command.is_empty() && text == group.settings.checkin_calendar_command) {
        let _ = tg.send_message(group.tg_chat_id, "匿名消息无法识别个人账号，请切换为个人身份后使用此功能。", None, None,
            Some(msg.message_id), msg.message_thread_id).await;
        return Ok(());
    }
    if ai_reply::handle(state,bot,group,msg,None).await? {return Ok(());}
    Ok(())
}

async fn handle_anonymous_checkin_callback(
    state: &AppState, bot: &BotRecord, tg: &TelegramClient, cb: &crate::telegram::CallbackQuery,
) -> AppResult<()> {
    let Some(msg) = cb.message.as_ref() else {
        let _ = tg.answer_callback_query(&cb.id, Some("请在群内使用签到按钮"), true).await;
        return Ok(());
    };
    let group = state.storage.get_group_by_chat(&bot.id, msg.chat.id).await?;
    let Some(group) = group.filter(|g| g.is_active && !g.settings.removed_from_management && g.bot_id == bot.id && g.chat_type == "supergroup") else {
        let _ = tg.answer_callback_query(&cb.id, Some("该群未启用或不属于此机器人"), true).await;
        return Ok(());
    };
    if cb.from.is_bot || cb.from.id <= 0 {
        let _ = tg.answer_callback_query(&cb.id, Some("无法确认个人身份"), true).await;
        return Ok(());
    }
    let admin = tg.get_chat_member(group.tg_chat_id, cb.from.id).await.ok().is_some_and(|role|
        role.user.id == cb.from.id && !role.user.is_bot && matches!(role.status.as_str(), "creator" | "administrator"));
    if !admin {
        let _ = tg.answer_callback_query(&cb.id, Some("此按钮仅供群管理员以个人身份签到"), true).await;
        return Ok(());
    }
    let _ = tg.answer_callback_query(&cb.id, Some("正在以你的个人账号签到"), false).await;
    let mut member = ensure_member(state, &group.id, &cb.from).await?;
    if let Err(error) = points::handle_checkin(state, bot, &group, tg, msg, &cb.from, &mut member).await {
        let _ = tg.send_message(group.tg_chat_id, "签到暂时失败，请稍后重试。", None, None, Some(msg.message_id), msg.message_thread_id).await;
        return Err(error);
    }
    Ok(())
}

/// Reconcile membership only after receiving a Telegram membership update or
/// after the caller has independently verified the bot's current membership.
pub(crate) async fn sync_group_membership(
    state: &AppState, bot: &BotRecord, chat: &Chat, active: bool,
) -> AppResult<Option<GroupRecord>> {
    if chat.chat_type == "private" { return Ok(None); }
    if active {
        ensure_group(state, bot, chat).await?;
    } else if state.storage.get_group_by_chat(&bot.id, chat.id).await?.is_none() {
        // A removal event for an unknown chat must not create a phantom group.
        return Ok(None);
    }
    state.storage.set_group_membership(&bot.id, chat.id, active).await?;
    let group = state.storage.get_group_by_chat(&bot.id, chat.id).await?;
    if let Some(group) = group.as_ref() {
        let sync_result = if !matches!(group.chat_type.as_str(), "group" | "supergroup") {
            Ok(())
        } else if active {
            match state.tg_client(bot) {
                Ok(tg) => sync_group_bot_commands(&tg, group.tg_chat_id, &group.settings.bot_commands).await,
                Err(error) => Err(error),
            }
        } else {
            match state.tg_client(bot) {
                Ok(tg) => {
                    let member = tg.delete_my_commands_scoped(&crate::telegram::BotCommandScope::Chat { chat_id: chat.id }).await;
                    let admins = tg.delete_my_commands_scoped(&crate::telegram::BotCommandScope::ChatAdministrators { chat_id: chat.id }).await;
                    member.and(admins).map(|_| ())
                }
                Err(error) => Err(error),
            }
        };
        if let Err(error) = sync_result {
            tracing::warn!(group_id=%group.id,error=%error,"Membership changed but Telegram command scopes could not be synchronized");
        }
    }
    Ok(group)
}

pub(crate) async fn ensure_group(state: &AppState, bot: &BotRecord, chat: &Chat) -> AppResult<GroupRecord> {
    let now = Utc::now().timestamp();
    if let Some(mut existing) = state.storage.get_group_by_chat(&bot.id, chat.id).await? {
        let new_title = chat.title.clone().unwrap_or_default();
        let title_changed = !new_title.is_empty() && existing.title != new_title;
        if title_changed || existing.chat_type != chat.chat_type || existing.is_forum != chat.is_forum {
            if title_changed { existing.title = new_title; }
            existing.chat_type = chat.chat_type.clone();
            existing.is_forum = chat.is_forum;
            existing.updated_at = now;
            return state.storage.upsert_group(&existing).await;
        }
        return Ok(existing);
    }

    let default_settings = state
        .storage
        .get_system_settings()
        .await
        .map(|s| s.default_group_settings)
        .unwrap_or_else(|_| GroupSettings::default());

    let g = GroupRecord {
        id: Uuid::new_v4().to_string(),
        bot_id: bot.id.clone(),
        tg_chat_id: chat.id,
        title: chat.title.clone().unwrap_or_else(|| format!("Group {}", chat.id)),
        chat_type: chat.chat_type.clone(),
        is_forum: chat.is_forum,
        is_active: true,
        settings: default_settings,
        created_at: now,
        updated_at: now,
    };
    let group = state.storage.upsert_group(&g).await?;
    if matches!(group.chat_type.as_str(), "group" | "supergroup") {
        match state.tg_client(bot) {
            Ok(tg) => if let Err(error) = sync_group_bot_commands(&tg, group.tg_chat_id, &group.settings.bot_commands).await {
                tracing::warn!(group_id=%group.id,error=%error,"New group registered but Telegram command menu sync failed");
            },
            Err(error) => tracing::warn!(group_id=%group.id,error=%error,"New group registered but Telegram client could not be created for command sync"),
        }
    }
    Ok(group)
}

async fn ensure_member(state: &AppState, group_id: &str, u: &TgUser) -> AppResult<GroupMember> {
    let now = Utc::now().timestamp();
    if let Some(mut m) = state.storage.get_member(group_id, u.id).await? {
        let uname = u.username.clone().unwrap_or_default();
        let lname = u.last_name.clone().unwrap_or_default();
        if m.username != uname || m.first_name != u.first_name || m.last_name != lname {
            m.username = uname;
            m.first_name = u.first_name.clone();
            m.last_name = lname;
            m.updated_at = now;
            state.storage.update_member(&m).await?;
        }
        return Ok(m);
    }

    let m = GroupMember {
        id: Uuid::new_v4().to_string(),
        group_id: group_id.to_string(),
        tg_user_id: u.id,
        username: u.username.clone().unwrap_or_default(),
        first_name: u.first_name.clone(),
        last_name: u.last_name.clone().unwrap_or_default(),
        points: 0,
        total_checkins: 0,
        checkin_streak: 0,
        last_checkin_date: String::new(),
        warns_count: 0,
        is_whitelisted: false,
        is_banned: false,
        is_muted: false,
        message_count: 0,
        last_points_msg_at: 0,
        daily_msg_points: 0,
        daily_msg_points_date: String::new(),
        invited_by_tg_id: None,
        custom_tag_ids: Vec::new(),
        joined_at: now,
        updated_at: now,
    };
    state.storage.upsert_member(&m).await
}
