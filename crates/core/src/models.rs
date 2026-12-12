use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSettings {
    #[serde(default = "default_site_name", deserialize_with = "deserialize_site_name")]
    pub site_name: String,
    #[serde(default)]
    pub default_public_url: String,
    #[serde(default = "default_max_bots")]
    pub max_bots_per_tenant: i64,
    #[serde(default)]
    pub allow_tenant_broadcast: bool,
    #[serde(default)]
    pub global_announcement: String,
    #[serde(default)]
    pub telegram_login_enabled: bool,
    #[serde(default)]
    pub telegram_login_bot_id: Option<String>,
    #[serde(default = "default_true")]
    pub telegram_owner_approval_required: bool,
    #[serde(default)]
    pub login_security: LoginSecuritySettings,
    #[serde(default)]
    pub default_group_settings: GroupSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginSecuritySettings {
    #[serde(default = "default_true")]
    pub captcha_enabled: bool,
    /// Show a challenge after this many failed attempts; zero means every login.
    #[serde(default = "default_captcha_after_failures")]
    pub captcha_after_failures: i64,
    #[serde(default = "default_login_failure_limit")]
    pub max_failed_attempts: i64,
    #[serde(default = "default_login_window_minutes")]
    pub failure_window_minutes: i64,
    #[serde(default = "default_login_ban_minutes")]
    pub ban_duration_minutes: i64,
    #[serde(default = "default_telegram_login_link_ttl_minutes")]
    pub telegram_link_ttl_minutes: i64,
}

impl Default for LoginSecuritySettings {
    fn default() -> Self {
        Self {
            captcha_enabled: true,
            captcha_after_failures: default_captcha_after_failures(),
            max_failed_attempts: default_login_failure_limit(),
            failure_window_minutes: default_login_window_minutes(),
            ban_duration_minutes: default_login_ban_minutes(),
            telegram_link_ttl_minutes: default_telegram_login_link_ttl_minutes(),
        }
    }
}

fn default_captcha_after_failures() -> i64 { 3 }
fn default_login_failure_limit() -> i64 { 5 }
fn default_login_window_minutes() -> i64 { 15 }
fn default_login_ban_minutes() -> i64 { 30 }
fn default_telegram_login_link_ttl_minutes() -> i64 { 120 }

fn default_site_name() -> String {
    "TegetBot — Telegram 社群运营管理平台".to_string()
}

fn deserialize_site_name<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let site_name = String::deserialize(deserializer)?;
    Ok(site_name.replace("TeleOps", "TegetBot").replace("TageBot", "TegetBot"))
}

fn default_max_bots() -> i64 {
    5
}

impl Default for SystemSettings {
    fn default() -> Self {
        Self {
            site_name: default_site_name(),
            default_public_url: String::new(),
            max_bots_per_tenant: default_max_bots(),
            allow_tenant_broadcast: true,
            global_announcement: String::new(),
            telegram_login_enabled: false,
            telegram_login_bot_id: None,
            telegram_owner_approval_required: true,
            login_security: LoginSecuritySettings::default(),
            default_group_settings: GroupSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginIpSecurityState {
    pub ip_address: String,
    pub failure_count: i64,
    pub window_started_at: i64,
    pub blocked_until: i64,
    pub manual_block: bool,
    pub reason: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginCaptchaChallenge {
    pub id: String,
    pub ip_address: String,
    pub answer_hash: String,
    pub question: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramLoginTicket {
    pub token_hash: String,
    pub bot_id: String,
    pub group_id: String,
    pub telegram_id: i64,
    pub expires_at: i64,
    pub consumed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub role: String, // super_admin | tenant_admin | group_mod
    #[serde(skip_serializing)]
    pub totp_secret: Option<String>,
    pub totp_enabled: bool,
    pub telegram_id: Option<i64>,
    pub is_active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupAccessGrant {
    pub group_id: String,
    pub user_id: String,
    pub granted_by: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramGroupAccessRequest {
    pub group_id: String,
    pub tg_chat_id: i64,
    pub telegram_id: i64,
    pub telegram_username: String,
    pub display_name: String,
    pub status: String,
    pub requested_at: i64,
    pub reviewed_by: Option<String>,
    pub reviewed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotRecord {
    pub id: String,
    pub owner_user_id: String,
    pub name: String,
    pub username: String,
    pub tg_bot_id: i64,
    #[serde(skip_serializing)]
    pub token_encrypted: String,
    #[serde(skip_serializing)]
    pub webhook_secret: String,
    pub webhook_url: String,
    pub mode: String, // webhook | polling
    pub is_active: bool,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomButton {
    pub text: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub callback_data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckinRecord {
    pub id: String,
    pub group_id: String,
    pub tg_user_id: i64,
    pub checkin_date: String, // YYYY-MM-DD
    pub is_makeup: bool,
    pub points_earned: i64,
    pub created_at: i64,
}

// --- Phase 1 PRD Configs (M1-02, M2-01/02/05/06/12, M3-03) ---

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NicknameFilterConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub block_keywords: String, // 逗号分隔黑名单关键词
    #[serde(default)]
    pub block_regex: String,
    #[serde(default)]
    pub block_no_username: bool,
    #[serde(default)]
    pub block_links_in_name: bool,
    #[serde(default = "default_kick_action")]
    pub action: String, // kick | ban | mute
}

fn default_kick_action() -> String { "kick".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidMessageConfig {
    #[serde(default = "default_min_chars")]
    pub min_chars: i64, // 默认 ≥2 字符
    #[serde(default = "default_true")]
    pub exclude_commands: bool,
    #[serde(default = "default_true")]
    pub exclude_forwards: bool,
    #[serde(default = "default_true")]
    pub exclude_pure_emoji: bool,
}

fn default_min_chars() -> i64 { 2 }

impl Default for ValidMessageConfig {
    fn default() -> Self {
        Self {
            min_chars: default_min_chars(),
            exclude_commands: true,
            exclude_forwards: true,
            exclude_pure_emoji: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ForceSubConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub required_chats: Vec<RequiredChat>,
    #[serde(default = "default_delete_30")]
    pub prompt_delete_secs: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LangWhitelistConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_allowed_langs")]
    pub allowed_scripts: Vec<String>, // zh | en | digit | ja | ko
    #[serde(default = "default_delete_action")]
    pub action: String, // delete | warn | mute
}

fn default_allowed_langs() -> Vec<String> { vec!["zh".into(), "en".into(), "digit".into()] }
fn default_delete_action() -> String { "delete".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntiFloodConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_flood_window")]
    pub window_secs: i64, // 默认 10 秒
    #[serde(default = "default_flood_max")]
    pub max_messages: i64, // 默认 6 条
    #[serde(default = "default_max_len")]
    pub max_text_length: i64, // 0=不限，默认 1500
    #[serde(default = "default_flood_action")]
    pub action: String, // delete | mute | warn | ban
    #[serde(default = "default_flood_mute")]
    pub mute_seconds: i64, // 默认 600 秒
}

fn default_flood_window() -> i64 { 10 }
fn default_flood_max() -> i64 { 6 }
fn default_max_len() -> i64 { 1500 }
fn default_flood_action() -> String { "mute".into() }
fn default_flood_mute() -> i64 { 600 }

impl Default for AntiFloodConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            window_secs: default_flood_window(),
            max_messages: default_flood_max(),
            max_text_length: default_max_len(),
            action: default_flood_action(),
            mute_seconds: default_flood_mute(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportConfig {
    #[serde(default = "default_report_command")]
    pub command: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_auto_delete_reports")]
    pub auto_delete_threshold: i64, // 累计 N 人举报自动删消息 (0=关闭)
    #[serde(default)]
    pub admin_log_chat_id: Option<i64>, // 管理日志群 ID（可选）
}

fn default_auto_delete_reports() -> i64 { 3 }
fn default_report_command() -> String { "举报".into() }

impl Default for ReportConfig {
    fn default() -> Self {
        Self {
            command: default_report_command(),
            enabled: true,
            auto_delete_threshold: default_auto_delete_reports(),
            admin_log_chat_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoReplyRule {
    pub id: String,
    pub group_id: String,
    pub keyword: String,
    pub match_type: String, // exact | contains | prefix | regex
    pub reply_text: String,
    pub delete_trigger: bool,
    pub delete_after_secs: i64,
    pub cooldown_secs: i64,
    pub priority: i64,
    pub is_active: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportLog {
    pub id: String,
    pub group_id: String,
    pub tg_chat_id: i64,
    pub target_msg_id: i64,
    pub target_user_id: i64,
    pub reporter_user_id: i64,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

// --- Phase 2 PRD Configs & Entities (M2-07/08/10, M4-05/06/07/08) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RandomDropConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_drop_chance")]
    pub chance_percent: i64, // 1-100 触发概率
    #[serde(default = "default_drop_min")]
    pub min_points: i64,
    #[serde(default = "default_drop_max")]
    pub max_points: i64,
    #[serde(default = "default_drop_cd")]
    pub cooldown_secs: i64,
}

fn default_drop_chance() -> i64 { 5 }
fn default_drop_min() -> i64 { 5 }
fn default_drop_max() -> i64 { 20 }
fn default_drop_cd() -> i64 { 300 }

impl Default for RandomDropConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            chance_percent: default_drop_chance(),
            min_points: default_drop_min(),
            max_points: default_drop_max(),
            cooldown_secs: default_drop_cd(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechStreakConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_streak_3")]
    pub milestone_3_bonus: i64,
    #[serde(default = "default_streak_7")]
    pub milestone_7_bonus: i64,
    #[serde(default = "default_streak_30")]
    pub milestone_30_bonus: i64,
}

fn default_streak_3() -> i64 { 10 }
fn default_streak_7() -> i64 { 30 }
fn default_streak_30() -> i64 { 150 }

impl Default for SpeechStreakConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            milestone_3_bonus: default_streak_3(),
            milestone_7_bonus: default_streak_7(),
            milestone_30_bonus: default_streak_30(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatCostConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub cost_per_message: i64, // 普通发言扣分
    #[serde(default)]
    pub cost_with_link: i64, // 带链接发言扣分
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedPacket {
    pub id: String,
    pub bot_id: String,
    pub group_id: String,
    pub tg_chat_id: i64,
    pub tg_message_id: i64,
    pub creator_tg_id: i64,
    pub creator_name: String,
    pub packet_type: String, // lucky | equal | password
    pub password: String,
    pub total_points: i64,
    pub remaining_points: i64,
    pub total_count: i64,
    pub remaining_count: i64,
    pub expires_at: i64,
    pub status: String, // active | finished | expired
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedPacketClaim {
    pub id: String,
    pub packet_id: String,
    pub tg_user_id: i64,
    pub display_name: String,
    pub amount: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MallCdKey {
    pub id: String,
    pub item_id: String,
    pub group_id: String,
    pub code: String,
    pub status: String, // available | claimed
    pub claimed_by_tg_id: Option<i64>,
    pub claimed_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteLinkRecord {
    pub id: String,
    pub group_id: String,
    pub creator_tg_id: i64,
    pub creator_name: String,
    pub invite_url: String,
    pub name: String,
    pub creates_join_request: bool,
    pub uses_count: i64,
    pub is_revoked: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserStreak {
    pub group_id: String,
    pub tg_user_id: i64,
    pub current_streak: i64,
    pub max_streak: i64,
    pub last_active_date: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupLotteryConfig {
    #[serde(default = "default_lottery_query_cmd")]
    pub query_command: String, // 默认：抽奖
    #[serde(default = "default_delete_30")]
    pub query_delete_secs: i64, // 默认：30 (0不删)
    #[serde(default)]
    pub pin_lottery_message: bool, // 抽奖消息置顶
    #[serde(default)]
    pub pin_result_message: bool, // 抽奖结果置顶
    #[serde(default = "default_participant_tpl")]
    pub participant_template: String, // {participateUserNickNameLink} {participateTime}
    #[serde(default = "default_join_success_tpl")]
    pub join_success_template: String,
    #[serde(default = "default_already_joined_tpl")]
    pub already_joined_template: String,
    #[serde(default = "default_join_failed_tpl")]
    pub join_failed_template: String,
    #[serde(default = "default_draw_prize_tpl")]
    pub draw_prize_template: String, // 🎉 {nickNameLink} 获得 {prizeName}
    #[serde(default = "default_draw_result_tpl")]
    pub draw_result_template: String,
    #[serde(default = "default_no_winner_tpl")]
    pub no_winner_template: String,
    #[serde(default)]
    pub silent_blacklist_enabled: bool, // 静默黑名单开关
    #[serde(default)]
    pub silent_blacklist_user_ids: String, // 逗号分隔 TG User ID
    #[serde(default = "default_congrats_dm_tpl")]
    pub congrats_dm_template: String,
    #[serde(default = "default_task_lottery_tpl")]
    pub task_lottery_template: String,
    #[serde(default = "default_cancel_refund_text")]
    pub cancel_refund_text: String,
    #[serde(default)]
    pub default_continuous_speech: i64, // 连续群内发言默认门槛
    #[serde(default)]
    pub default_min_points: i64, // 最低持有积分默认门槛
    #[serde(default = "default_prize_list_tpl")]
    pub prize_list_template: String, // <b>{prizeName}</b> X <b>{prizeCount}</b>
    #[serde(default = "default_basic_lottery_tpl")]
    pub basic_lottery_template: String,
    #[serde(default = "default_lotto_join_tpl")]
    pub lotto_join_template: String,
    #[serde(default = "default_lotto_lottery_tpl")]
    pub lotto_lottery_template: String,
    #[serde(default = "default_points_lottery_tpl")]
    pub points_lottery_template: String,
    #[serde(default = "default_speech_lottery_tpl")]
    pub speech_lottery_template: String,
    #[serde(default = "default_cancel_group_notice_tpl")]
    pub cancel_group_notice_template: String,
    #[serde(default = "default_no_lottery_tpl")]
    pub no_lottery_template: String,
    #[serde(default = "default_draw_no_participants_tpl")]
    pub draw_no_participants_template: String,
    #[serde(default = "default_cond_sync_confirm_tpl")]
    pub condition_sync_confirm_template: String,
    #[serde(default = "default_query_summary_tpl")]
    pub query_summary_template: String,
    #[serde(default)]
    pub default_sponsor: String, // 默认开奖赞助商（用户名或ID）
}

fn default_lottery_query_cmd() -> String { "抽奖".into() }
fn default_participant_tpl() -> String { "{participateUserNickNameLink} {participateTime}".into() }
fn default_join_success_tpl() -> String { "🎉 参与成功！祝你好运！".into() }
fn default_already_joined_tpl() -> String { "ℹ️ 你已经参与过本次抽奖啦，请耐心等待开奖！".into() }
fn default_join_failed_tpl() -> String { "❌ 参与失败：{reason}".into() }
fn default_draw_prize_tpl() -> String { "🎉 {nickNameLink} 获得 {prizeName}".into() }
fn default_draw_result_tpl() -> String {
    "🎊 <b>开奖公告：{title}</b>\n\n👥 参与总人数：<b>{total}</b>\n\n🏆 <b>中奖名单</b>：\n{winnersList}\n\n{sponsorLine}\n\n🤝 赞助商或群管理员请在本群回复机器人消息发送「核销 1234」，或使用 <code>/hx 1234</code>。".into()
}
fn default_no_winner_tpl() -> String { "😢 本场活动无人中奖，感谢大家参与！".into() }
fn default_congrats_dm_tpl() -> String {
    "🎉 <b>恭喜中奖！</b>\n\n您在抽奖「<b>{title}</b>」中获得了：<b>{prizeName}</b>\n{sponsorLine}\n\n请私聊本群机器人发送「中奖码」获取 15 分钟有效核销码，再由赞助商或群管理员核销。".into()
}
fn default_task_lottery_tpl() -> String {
    "🎯 <b>任务抽奖：{title}</b>\n{prizeList}\n\n📋 <b>完成条件即可参与</b>：\n{conditions}\n\n{drawRule}\n📊 当前参与：<b>{participants}</b> 人".into()
}
fn default_cancel_refund_text() -> String { "活动已取消，您参与抽奖消耗的积分已自动退还。".into() }
fn default_prize_list_tpl() -> String { "<b>{prizeName}</b> X <b>{prizeCount}</b>".into() }
fn default_basic_lottery_tpl() -> String {
    "🎉 <b>抽奖活动：{title}</b>{desc}\n🎁 <b>奖品列表</b>：\n{prizeList}\n\n📋 <b>参与条件</b>：\n{conditions}\n\n{drawRule}\n📊 当前参与：<b>{participants}</b> 人".into()
}
fn default_lotto_join_tpl() -> String { "🎰 乐透投注成功！当前奖池参与人数：{participants} 人".into() }
fn default_lotto_lottery_tpl() -> String {
    "🎰 <b>乐透抽奖：{title}</b>{desc}\n🎁 <b>奖品列表</b>：\n{prizeList}\n\n{conditions}\n{drawRule}\n📊 当前参与：<b>{participants}</b> 人".into()
}
fn default_points_lottery_tpl() -> String {
    "💰 <b>积分抽奖：{title}</b>{desc}\n🎁 <b>奖品列表</b>：\n{prizeList}\n\n📋 <b>积分门槛</b>：\n{conditions}\n{drawRule}\n📊 当前参与：<b>{participants}</b> 人".into()
}
fn default_speech_lottery_tpl() -> String {
    "💬 <b>发言活跃抽奖：{title}</b>{desc}\n🎁 <b>奖品列表</b>：\n{prizeList}\n\n📋 <b>发言条件</b>：\n{conditions}\n{drawRule}\n📊 当前参与：<b>{participants}</b> 人".into()
}
fn default_cancel_group_notice_tpl() -> String {
    "⚠️ <b>抽奖活动已取消：{title}</b>\n\n{refundNote}".into()
}
fn default_no_lottery_tpl() -> String { "📭 本群当前暂无进行中的抽奖活动，敬请期待！".into() }
fn default_draw_no_participants_tpl() -> String { "😢 <b>抽奖「{title}」开奖失败</b>：本场无人参与，已自动流拍。".into() }
fn default_cond_sync_confirm_tpl() -> String { "✅ 参与条件校验已同步确认，您符合全部参与资格！".into() }
fn default_query_summary_tpl() -> String {
    "🎁 <b>本群进行中的抽奖活动（共 {count} 场）</b>\n\n{list}".into()
}

impl Default for GroupLotteryConfig {
    fn default() -> Self {
        Self {
            query_command: default_lottery_query_cmd(),
            query_delete_secs: default_delete_30(),
            pin_lottery_message: true,
            pin_result_message: false,
            participant_template: default_participant_tpl(),
            join_success_template: default_join_success_tpl(),
            already_joined_template: default_already_joined_tpl(),
            join_failed_template: default_join_failed_tpl(),
            draw_prize_template: default_draw_prize_tpl(),
            draw_result_template: default_draw_result_tpl(),
            no_winner_template: default_no_winner_tpl(),
            silent_blacklist_enabled: false,
            silent_blacklist_user_ids: String::new(),
            congrats_dm_template: default_congrats_dm_tpl(),
            task_lottery_template: default_task_lottery_tpl(),
            cancel_refund_text: default_cancel_refund_text(),
            default_continuous_speech: 0,
            default_min_points: 0,
            prize_list_template: default_prize_list_tpl(),
            basic_lottery_template: default_basic_lottery_tpl(),
            lotto_join_template: default_lotto_join_tpl(),
            lotto_lottery_template: default_lotto_lottery_tpl(),
            points_lottery_template: default_points_lottery_tpl(),
            speech_lottery_template: default_speech_lottery_tpl(),
            cancel_group_notice_template: default_cancel_group_notice_tpl(),
            no_lottery_template: default_no_lottery_tpl(),
            draw_no_participants_template: default_draw_no_participants_tpl(),
            condition_sync_confirm_template: default_cond_sync_confirm_tpl(),
            query_summary_template: default_query_summary_tpl(),
            default_sponsor: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupSettings {
    /// A channel or inactive group removed from management; history is retained.
    #[serde(default)]
    pub removed_from_management: bool,
    #[serde(default)]
    pub ai_reply: AiReplyConfig,
    // Verification
    #[serde(default = "default_true")]
    pub verify_enabled: bool,
    #[serde(default = "default_verify_mode")]
    pub verify_mode: String, // button | math | emoji
    #[serde(default = "default_verify_timeout")]
    pub verify_timeout_secs: i64,
    #[serde(default = "default_max_attempts")]
    pub verify_max_attempts: i64,
    #[serde(default = "default_welcome_text")]
    pub welcome_text: String,
    #[serde(default)]
    pub welcome_delete_secs: i64, // M1-05 欢迎消息自动删除(秒, 0=不删)
    #[serde(default = "default_true")]
    pub delete_join_service_msg: bool,
    #[serde(default)]
    pub anti_raid_threshold: i64, // Anti-Raid 10秒内进群阈值（默认 20，0=关闭）
    #[serde(default)]
    pub nickname_filter: NicknameFilterConfig, // M1-02 昵称过滤
    #[serde(default)]
    pub valid_message: ValidMessageConfig, // M2-01 有效发言
    #[serde(default)]
    pub force_sub: ForceSubConfig, // M2-05 强制关注
    #[serde(default)]
    pub lang_whitelist: LangWhitelistConfig, // M2-06 语言白名单
    #[serde(default)]
    pub anti_flood: AntiFloodConfig, // M2-12 刷屏处理
    #[serde(default)]
    pub report: ReportConfig, // M2-02 群聊举报
    #[serde(default)]
    pub level_content_permissions: LevelContentConfig,
    #[serde(default)]
    pub curfew: CurfewConfig,

    // Moderation
    #[serde(default = "default_warn_mute_limit")]
    pub warn_mute_threshold: i64,
    #[serde(default = "default_warn_ban_limit")]
    pub warn_ban_threshold: i64,
    #[serde(default = "default_mute_secs")]
    pub warn_mute_seconds: i64,
    #[serde(default)]
    pub block_links: bool,
    #[serde(default)]
    pub block_forwards: bool,

    // Group-owned levels use the current spendable points balance.
    #[serde(default = "default_points_levels")]
    pub points_levels: Vec<PointsLevel>,
    #[serde(default)]
    pub telegram_level_tags_enabled: bool,
    /// Operator-managed application badges that can be assigned to members.
    /// These remain separate from Telegram's single native member tag.
    #[serde(default)]
    pub custom_user_tags: Vec<CustomUserTag>,

    // Points & Check-in (Full Customizable Check-in Suite)
    #[serde(default = "default_true")]
    pub checkin_enabled: bool,
    #[serde(default)]
    pub checkin_filter_auto_send: bool, // 过滤自动发送签到（转发/ViaBot/频道自动消息）
    #[serde(default = "default_checkin_keyword")]
    pub checkin_keyword: String, // 默认：签到
    #[serde(default = "default_delete_30")]
    pub checkin_auto_delete_secs: i64, // 指令自动删除(秒)，默认 30
    #[serde(default = "default_checkin_base")]
    pub checkin_base_points: i64, // 签到奖励积分，默认 1
    #[serde(default = "default_checkin_streak_bonus")]
    pub checkin_streak_bonus: i64,
    #[serde(default = "default_checkin_max_streak")]
    pub checkin_max_streak_bonus: i64,
    #[serde(default = "default_timezone_offset")]
    pub timezone_offset_hours: i32,

    // Check-in Success & Duplicate Templates + Buttons
    #[serde(default = "default_checkin_success_tpl")]
    pub checkin_success_template: String,
    #[serde(default)]
    pub checkin_success_buttons: Vec<CustomButton>,
    #[serde(default = "default_checkin_dup_tpl")]
    pub checkin_duplicate_template: String,
    #[serde(default)]
    pub checkin_duplicate_buttons: Vec<CustomButton>,

    // Check-in Streak Leaderboard
    #[serde(default = "default_checkin_rank_cmd")]
    pub checkin_rank_command: String, // 默认：签到排行
    #[serde(default = "default_delete_30")]
    pub checkin_rank_delete_secs: i64, // 默认：30
    #[serde(default = "default_checkin_rank_header")]
    pub checkin_rank_header: String, // 默认：🔥 连续签到排行榜{rank}，第 {pageNumber}/{totalPage} 页
    #[serde(default = "default_checkin_rank_row")]
    pub checkin_rank_row_template: String,
    #[serde(default)]
    pub checkin_rank_buttons: Vec<CustomButton>,
    #[serde(default = "default_checkin_rank_empty")]
    pub checkin_rank_empty_text: String,
    #[serde(default)]
    pub checkin_rank_empty_buttons: Vec<CustomButton>,
    #[serde(default = "default_checkin_unknown_user")]
    pub checkin_rank_unknown_user: String, // 默认：未知成员

    // Check-in Calendar & Makeup
    #[serde(default = "default_checkin_cal_cmd")]
    pub checkin_calendar_command: String, // 默认：签到日历
    #[serde(default = "default_delete_30")]
    pub checkin_calendar_delete_secs: i64, // 默认：30
    #[serde(default = "default_checkin_cal_tpl")]
    pub checkin_calendar_template: String,
    #[serde(default)]
    pub checkin_calendar_buttons: Vec<CustomButton>,
    #[serde(default = "default_checkin_cal_empty")]
    pub checkin_calendar_empty_text: String, // 默认：本月暂无签到记录。
    #[serde(default = "default_makeup_select_tpl")]
    pub checkin_makeup_select_template: String,
    #[serde(default)]
    pub checkin_makeup_select_buttons: Vec<CustomButton>,
    #[serde(default = "default_makeup_success_tpl")]
    pub checkin_makeup_success_template: String,
    #[serde(default)]
    pub checkin_makeup_success_buttons: Vec<CustomButton>,
    #[serde(default = "default_makeup_no_dates")]
    pub checkin_makeup_no_dates_text: String, // 默认：本月没有可补签日期。
    #[serde(default = "default_makeup_invalid")]
    pub checkin_makeup_invalid_date_text: String, // 默认：该日期不可补签或已经签到。

    #[serde(default = "default_true")]
    pub msg_points_enabled: bool,
    #[serde(default = "default_msg_points")]
    pub msg_points_amount: i64,
    #[serde(default = "default_msg_cooldown")]
    pub msg_points_cooldown_secs: i64,
    #[serde(default = "default_msg_daily_cap")]
    pub msg_points_daily_cap: i64,

    // EchoWaveBot-style Keyword / Showcase Points (e.g. 晒单/打卡)
    #[serde(default)]
    pub keyword_points_enabled: bool,
    #[serde(default = "default_keyword_list")]
    pub keyword_points_list: String, // comma-separated, e.g. "晒单,打卡,盈,损"
    #[serde(default = "default_keyword_amount")]
    pub keyword_points_amount: i64,

    // Referral & Invite Links
    #[serde(default = "default_true")]
    pub referral_enabled: bool,
    #[serde(default = "default_referral_points")]
    pub referral_reward_points: i64,
    #[serde(default)]
    pub invite_require_approval: bool, // M6-06 入群审批开关

    // Group Lottery Suite Config
    #[serde(default)]
    pub lottery: GroupLotteryConfig,

    #[serde(default)]
    pub service_feedback: ServiceFeedbackConfig,

    /// Per-chat Telegram command menu visibility (members/admins/hidden).
    #[serde(default)]
    pub bot_commands: GroupBotCommandConfig,

    // Phase 2 Engagement Configs
    #[serde(default)]
    pub random_drop: RandomDropConfig,
    #[serde(default)]
    pub speech_streak: SpeechStreakConfig,
    #[serde(default)]
    pub chat_cost: ChatCostConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupBotCommandConfig {
    /// Command name -> `members`, `admins`, or `hidden`. Missing commands use
    /// the safe default: common member commands are public, other group
    /// commands are admin-only.
    #[serde(default)]
    pub visibility: std::collections::BTreeMap<String, String>,
}

fn default_true() -> bool { true }
fn default_verify_mode() -> String { "math".to_string() }
fn default_verify_timeout() -> i64 { 120 }
fn default_max_attempts() -> i64 { 3 }
fn default_welcome_text() -> String {
    "🎉 欢迎 {user} 加入 <b>{group}</b>！发送 /checkin 每日签到领积分，发送 /shop 查看积分商城。".to_string()
}
fn default_warn_mute_limit() -> i64 { 3 }
fn default_warn_ban_limit() -> i64 { 5 }
fn default_mute_secs() -> i64 { 86400 }
fn default_checkin_keyword() -> String { "签到".to_string() }
fn default_delete_30() -> i64 { 30 }
fn default_checkin_base() -> i64 { 1 }
fn default_checkin_streak_bonus() -> i64 { 0 }
fn default_checkin_max_streak() -> i64 { 20 }
fn default_timezone_offset() -> i32 { 8 }
fn default_checkin_success_tpl() -> String {
    "✅ {user} <b>签到成功！</b>\n💰 获得积分：<b>+{earned}</b>\n🔥 连续签到：<b>{streak}</b> 天\n🏦 当前总积分：<b>{points}</b>".to_string()
}
fn default_checkin_dup_tpl() -> String {
    "📅 {user} 你今天已经签到过了！\n🔥 连续签到：<b>{streak}</b> 天 | 🏦 当前积分：<b>{points}</b>".to_string()
}
fn default_checkin_rank_cmd() -> String { "签到排行".to_string() }
fn default_checkin_rank_header() -> String { "🔥 连续签到排行榜{rank}，第 {pageNumber}/{totalPage} 页".to_string() }
fn default_checkin_rank_row() -> String { "{medal} {user} — 连续 <b>{streak}</b> 天（累计 {total} 次 / {points} 分）".to_string() }
fn default_checkin_rank_empty() -> String { "📊 暂无连续签到排行数据，快发送「签到」抢占榜首吧！".to_string() }
fn default_checkin_unknown_user() -> String { "未知成员".to_string() }
fn default_checkin_cal_cmd() -> String { "签到日历".to_string() }
fn default_checkin_cal_tpl() -> String {
    "📅 <b>{user} 的 {month} 签到日历</b>\n\n<pre>{calendar}</pre>\n\n✅ 本月已签：<b>{signedDays}</b> 天 | ⏳ 可补签：<b>{missedDays}</b> 天\n🔥 当前连签：<b>{streak}</b> 天 | 💰 积分：<b>{points}</b>".to_string()
}
fn default_checkin_cal_empty() -> String { "本月暂无签到记录。".to_string() }
fn default_makeup_select_tpl() -> String {
    "📝 <b>补签日期选择（{month}）</b>\n\n{user}，请点击下方日期按钮进行补签（本月可补签 <b>{missedDays}</b> 天）：".to_string()
}
fn default_makeup_success_tpl() -> String {
    "✅ <b>补签成功！</b>\n\n👤 成员：{user}\n📅 补签日期：<b>{date}</b>\n💰 奖励积分：<b>+{earned}</b>（当前余额：{points}）\n🔥 当前连签：<b>{streak}</b> 天".to_string()
}
fn default_makeup_no_dates() -> String { "本月没有可补签日期。".to_string() }
fn default_makeup_invalid() -> String { "该日期不可补签或已经签到。".to_string() }
fn default_msg_points() -> i64 { 1 }
fn default_msg_cooldown() -> i64 { 60 }
fn default_msg_daily_cap() -> i64 { 20 }
fn default_keyword_list() -> String { "晒单,打卡".to_string() }
fn default_keyword_amount() -> i64 { 5 }
fn default_referral_points() -> i64 { 30 }

impl Default for GroupSettings {
    fn default() -> Self {
        Self {
            removed_from_management: false,
            verify_enabled: default_true(),
            verify_mode: default_verify_mode(),
            verify_timeout_secs: default_verify_timeout(),
            verify_max_attempts: default_max_attempts(),
            welcome_text: default_welcome_text(),
            welcome_delete_secs: 60,
            delete_join_service_msg: default_true(),
            anti_raid_threshold: 20,
            nickname_filter: NicknameFilterConfig::default(),
            valid_message: ValidMessageConfig::default(),
            force_sub: ForceSubConfig::default(),
            lang_whitelist: LangWhitelistConfig::default(),
            anti_flood: AntiFloodConfig::default(),
            report: ReportConfig::default(),
            level_content_permissions: LevelContentConfig::default(),
            curfew: CurfewConfig::default(),
            warn_mute_threshold: default_warn_mute_limit(),
            warn_ban_threshold: default_warn_ban_limit(),
            warn_mute_seconds: default_mute_secs(),
            block_links: false,
            block_forwards: false,
            points_levels: default_points_levels(),
            telegram_level_tags_enabled: false,
            custom_user_tags: Vec::new(),
            ai_reply: AiReplyConfig::default(),
            checkin_enabled: default_true(),
            checkin_filter_auto_send: false,
            checkin_keyword: default_checkin_keyword(),
            checkin_auto_delete_secs: default_delete_30(),
            checkin_base_points: default_checkin_base(),
            checkin_streak_bonus: default_checkin_streak_bonus(),
            checkin_max_streak_bonus: default_checkin_max_streak(),
            timezone_offset_hours: default_timezone_offset(),
            checkin_success_template: default_checkin_success_tpl(),
            checkin_success_buttons: Vec::new(),
            checkin_duplicate_template: default_checkin_dup_tpl(),
            checkin_duplicate_buttons: Vec::new(),
            checkin_rank_command: default_checkin_rank_cmd(),
            checkin_rank_delete_secs: default_delete_30(),
            checkin_rank_header: default_checkin_rank_header(),
            checkin_rank_row_template: default_checkin_rank_row(),
            checkin_rank_buttons: Vec::new(),
            checkin_rank_empty_text: default_checkin_rank_empty(),
            checkin_rank_empty_buttons: Vec::new(),
            checkin_rank_unknown_user: default_checkin_unknown_user(),
            checkin_calendar_command: default_checkin_cal_cmd(),
            checkin_calendar_delete_secs: default_delete_30(),
            checkin_calendar_template: default_checkin_cal_tpl(),
            checkin_calendar_buttons: Vec::new(),
            checkin_calendar_empty_text: default_checkin_cal_empty(),
            checkin_makeup_select_template: default_makeup_select_tpl(),
            checkin_makeup_select_buttons: Vec::new(),
            checkin_makeup_success_template: default_makeup_success_tpl(),
            checkin_makeup_success_buttons: Vec::new(),
            checkin_makeup_no_dates_text: default_makeup_no_dates(),
            checkin_makeup_invalid_date_text: default_makeup_invalid(),
            msg_points_enabled: default_true(),
            msg_points_amount: default_msg_points(),
            msg_points_cooldown_secs: default_msg_cooldown(),
            msg_points_daily_cap: default_msg_daily_cap(),
            keyword_points_enabled: false,
            keyword_points_list: default_keyword_list(),
            keyword_points_amount: default_keyword_amount(),
            referral_enabled: default_true(),
            referral_reward_points: default_referral_points(),
            invite_require_approval: false,
            lottery: GroupLotteryConfig::default(),
            service_feedback: ServiceFeedbackConfig::default(),
            bot_commands: GroupBotCommandConfig::default(),
            random_drop: RandomDropConfig::default(),
            speech_streak: SpeechStreakConfig::default(),
            chat_cost: ChatCostConfig::default(),
        }
    }
}

/// Reusable post-service feedback policy. Cases are sourced by a feature such
/// as lottery redemption; reports are stored independently of that feature.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServiceFeedbackConfig {
    pub enabled: bool,
    pub due_days: i64,
    /// none | deduct_points | mute | ban
    pub penalty_action: String,
    pub penalty_points: i64,
    pub mute_seconds: i64,
    pub service_label: String,
    pub satisfaction_prompt: String,
    pub service_quality_prompt: String,
    pub staff_quality_prompt: String,
    pub report_prompt: String,
    pub overdue_notice_template: String,
    pub private_prompt: String,
}

impl Default for ServiceFeedbackConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            due_days: 3,
            penalty_action: "none".into(),
            penalty_points: 50,
            mute_seconds: 3600,
            service_label: "老师服务体验".into(),
            satisfaction_prompt: "请评价本次体验的整体满意度：".into(),
            service_quality_prompt: "请评价本次服务质量：".into(),
            staff_quality_prompt: "请评价老师/服务人员的专业度、沟通与服务态度：".into(),
            report_prompt: "请补充文字体验报告（最多 2000 字），请勿填写身份证、住址、联系方式等敏感个人信息。".into(),
            overdue_notice_template: "⚠️ {user} 尚未在规定时间内提交「{service}」体验报告，请私聊本群机器人发送“体验报告”补充反馈。".into(),
            private_prompt: "请在本群机器人这里完成「{service}」体验报告。".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiReplyConfig {
    pub enabled: bool,
    pub endpoint: String,
    pub model: String,
    pub system_prompt: String,
    pub api_key_encrypted: String,
    pub cooldown_seconds: u64,
}
impl Default for AiReplyConfig {
    fn default() -> Self { Self { enabled:false, endpoint:String::new(), model:String::new(), system_prompt:String::new(), api_key_encrypted:String::new(), cooldown_seconds:10 } }
}

#[derive(Debug, Clone, Serialize)]
pub struct CurfewConfig {
    pub schedule_enabled: bool,
    pub commands_enabled: bool,
    pub windows: Vec<CurfewWindow>,
    pub start_command: String,
    pub end_command: String,
    pub command_mapping_version: u8,
    pub start_notice: String,
    pub end_notice: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurfewWindow { pub weekdays: Vec<u8>, pub start_minute: u16, pub end_minute: u16 }
fn default_curfew_start_command() -> String { "下课".into() }
fn default_curfew_end_command() -> String { "上课".into() }
fn default_curfew_start_notice() -> String { "🔇 当前为{start_command}状态，群内暂时禁止发言，请{end_command}后再来！".into() }
fn default_curfew_end_notice() -> String { "🔊 当前已{end_command}，宵禁解除，群友可以正常发言。".into() }

#[derive(Deserialize)]
struct CurfewConfigWire {
    #[serde(default)] schedule_enabled: bool,
    #[serde(default)] commands_enabled: bool,
    #[serde(default)] windows: Vec<CurfewWindow>,
    #[serde(default = "default_curfew_start_command")] start_command: String,
    #[serde(default = "default_curfew_end_command")] end_command: String,
    #[serde(default)] command_mapping_version: u8,
    #[serde(default = "default_curfew_start_notice")] start_notice: String,
    #[serde(default = "default_curfew_end_notice")] end_notice: String,
}

impl<'de> Deserialize<'de> for CurfewConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer:D)->Result<Self,D::Error> {
        let mut wire=CurfewConfigWire::deserialize(deserializer)?;
        // Only the old shipped default pair is migrated. Custom command pairs
        // are retained, and the version marker preserves explicit later edits.
        if wire.command_mapping_version==0 && wire.start_command=="上课" && wire.end_command=="下课" {
            std::mem::swap(&mut wire.start_command,&mut wire.end_command);
        }
        Ok(Self{schedule_enabled:wire.schedule_enabled,commands_enabled:wire.commands_enabled,windows:wire.windows,
            start_command:wire.start_command,end_command:wire.end_command,command_mapping_version:1,
            start_notice:wire.start_notice,end_notice:wire.end_notice})
    }
}
impl Default for CurfewConfig {
    fn default() -> Self { Self { schedule_enabled:false, commands_enabled:false, windows:Vec::new(), start_command:default_curfew_start_command(), end_command:default_curfew_end_command(), command_mapping_version:1, start_notice:default_curfew_start_notice(), end_notice:default_curfew_end_notice() } }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurfewState {
    pub tg_chat_id: i64, pub group_id: String, pub bot_id: String, pub phase: String,
    pub original_json: String, pub applied_json: String, pub override_value: Option<i64>, pub override_until: Option<i64>,
    pub lease_token: String, pub lease_until: i64, pub last_error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelContentConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub rules: Vec<LevelContentRule>,
    #[serde(default = "default_level_content_notice")]
    pub notice: String,
    #[serde(default)]
    pub notices: std::collections::HashMap<String, String>,
    #[serde(default = "default_level_allow_command")]
    pub whitelist_add_command: String,
    #[serde(default = "default_level_remove_command")]
    pub whitelist_remove_command: String,
    #[serde(default = "default_level_added_notice")]
    pub whitelist_added_notice: String,
    #[serde(default = "default_level_removed_notice")]
    pub whitelist_removed_notice: String,
}

fn default_level_allow_command() -> String { "加入白名单".into() }
fn default_level_remove_command() -> String { "移出白名单".into() }
fn default_level_added_notice() -> String { "已将 {user} 加入等级权限白名单。".into() }
fn default_level_removed_notice() -> String { "已将 {user} 移出等级权限白名单。".into() }

fn default_level_content_notice() -> String {
    "{user}，当前等级为「{level}」，需要达到「{required_level}」才可以发送{type}。请继续提升等级！".into()
}

impl Default for LevelContentConfig {
    fn default() -> Self { Self { enabled: false, rules: Vec::new(), notice: default_level_content_notice(), notices: Default::default(), whitelist_add_command:default_level_allow_command(), whitelist_remove_command:default_level_remove_command(), whitelist_added_notice:default_level_added_notice(), whitelist_removed_notice:default_level_removed_notice() } }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelContentRule {
    pub min_points: i64,
    #[serde(default = "default_true")] pub text: bool,
    #[serde(default = "default_true")] pub stickers: bool,
    #[serde(default = "default_true")] pub photos: bool,
    #[serde(default = "default_true")] pub videos: bool,
    #[serde(default = "default_true")] pub links: bool,
    #[serde(default = "default_true")] pub documents: bool,
    #[serde(default = "default_true")] pub audio: bool,
    #[serde(default = "default_true")] pub voice: bool,
    #[serde(default = "default_true")] pub polls: bool,
}

impl Default for LevelContentRule {
    fn default() -> Self { Self { min_points: 0, text: true, stickers: true, photos: true, videos: true, links: true, documents:true, audio:true, voice:true, polls:true } }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PointsLevel {
    pub label: String,
    pub min_points: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PointsLevelProgress {
    pub label: String,
    pub min_points: i64,
    pub next_label: Option<String>,
    pub points_to_next: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomUserTag {
    pub id: String,
    pub label: String,
}

pub fn default_points_levels() -> Vec<PointsLevel> {
    [("社群新人", 0), ("青铜成员", 100), ("白银活跃", 300),
        ("黄金骨干", 800), ("钻石先锋", 2000), ("传奇元老", 5000)]
        .into_iter().map(|(label, min_points)| PointsLevel { label: label.into(), min_points }).collect()
}

impl GroupSettings {
    pub fn validate_level_content_permissions(&self) -> Result<(), &'static str> {
        let cfg = &self.level_content_permissions;
        if cfg.notice.chars().count() > 500 { return Err("等级权限提示词最多 500 字"); }
        if cfg.notices.len() > 9 || cfg.notices.iter().any(|(kind, text)| !["text", "stickers", "photos", "videos", "links", "documents", "audio", "voice", "polls"].contains(&kind.as_str()) || text.chars().count() > 500) { return Err("等级权限分类提示词无效或超过 500 字"); }
        if cfg.whitelist_added_notice.chars().count() > 500 || cfg.whitelist_removed_notice.chars().count() > 500 { return Err("白名单提示词最多 500 字"); }
        let mut thresholds = std::collections::HashSet::new();
        for rule in &cfg.rules {
            if !self.points_levels.iter().any(|level| level.min_points == rule.min_points) || !thresholds.insert(rule.min_points) {
                return Err("等级权限必须对应不重复的等级积分门槛");
            }
        }
        Ok(())
    }
    pub fn validate_custom_user_tags(&self) -> Result<(), &'static str> {
        if self.custom_user_tags.len() > 30 {
            return Err("自定义用户标签最多 30 个");
        }
        let mut ids = std::collections::HashSet::new();
        let mut labels = std::collections::HashSet::new();
        for tag in &self.custom_user_tags {
            if tag.id.is_empty() || tag.id.len() > 64
                || !tag.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || !ids.insert(tag.id.to_ascii_lowercase()) {
                return Err("自定义标签 ID 无效或重复，请刷新后重试");
            }
            if tag.label.trim() != tag.label || tag.label.is_empty() || tag.label.chars().count() > 24
                || tag.label.chars().any(char::is_control)
                || !labels.insert(tag.label.to_lowercase()) {
                return Err("自定义标签名称需为 1 至 24 个字符，且不能重复或包含首尾空格");
            }
        }
        Ok(())
    }

    pub fn validate_points_levels(&self) -> Result<(), &'static str> {
        if self.points_levels.is_empty() || self.points_levels.len() > 30 {
            return Err("等级数量必须为 1 至 30 个");
        }
        if self.points_levels[0].min_points != 0 {
            return Err("首个等级的积分门槛必须为 0");
        }
        let mut previous = -1;
        let mut labels = std::collections::HashSet::new();
        for level in &self.points_levels {
            if level.min_points <= previous || level.min_points > 9_007_199_254_740_991 {
                return Err("等级积分门槛必须严格递增，且不能超过 9007199254740991");
            }
            let label = level.label.as_str();
            if label.trim() != label || label.is_empty() || label.chars().count() > 16
                || !label.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')) {
                return Err("等级标签需为 1 至 16 个字符，仅支持文字、数字、空格、横线和下划线，且首尾不能有空格");
            }
            if !labels.insert(label.to_lowercase()) { return Err("等级标签不能重复"); }
            previous = level.min_points;
        }
        Ok(())
    }

    pub fn point_level(&self, points: i64) -> PointsLevelProgress {
        // Existing settings deserialize defaults. Also tolerate corrupt/empty
        // lists on read without panicking or displaying a fabricated threshold.
        let fallback;
        let levels = if self.validate_points_levels().is_ok() { &self.points_levels } else {
            fallback = default_points_levels();
            &fallback
        };
        let balance = points.max(0);
        let index = levels.iter().rposition(|level| level.min_points <= balance).unwrap_or(0);
        let current = &levels[index];
        let next = levels.get(index + 1);
        PointsLevelProgress {
            label: current.label.clone(),
            min_points: current.min_points,
            next_label: next.map(|level| level.label.clone()),
            points_to_next: next.map_or(0, |level| level.min_points.saturating_sub(balance)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupRecord {
    pub id: String,
    pub bot_id: String,
    pub tg_chat_id: i64,
    pub title: String,
    pub chat_type: String,
    pub is_forum: bool,
    pub is_active: bool,
    pub settings: GroupSettings,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupMember {
    pub id: String,
    pub group_id: String,
    pub tg_user_id: i64,
    pub username: String,
    pub first_name: String,
    pub last_name: String,
    pub points: i64,
    pub total_checkins: i64,
    pub checkin_streak: i64,
    pub last_checkin_date: String,
    pub warns_count: i64,
    pub is_whitelisted: bool,
    pub is_banned: bool,
    pub is_muted: bool,
    pub message_count: i64,
    pub last_points_msg_at: i64,
    pub daily_msg_points: i64,
    pub daily_msg_points_date: String,
    pub invited_by_tg_id: Option<i64>,
    /// IDs of application-managed custom badges assigned to this member.
    #[serde(default)]
    pub custom_tag_ids: Vec<String>,
    pub joined_at: i64,
    pub updated_at: i64,
}

impl GroupMember {
    pub fn display_name(&self) -> String {
        let full = format!("{} {}", self.first_name, self.last_name).trim().to_string();
        if !full.is_empty() {
            full
        } else if !self.username.is_empty() {
            format!("@{}", self.username)
        } else {
            self.tg_user_id.to_string()
        }
    }

    pub fn rank_title(&self) -> &'static str {
        match self.points {
            p if p >= 5000 => "👑 传奇元老",
            p if p >= 2000 => "💎 钻石先锋",
            p if p >= 800 => "🥇 黄金骨干",
            p if p >= 300 => "🥈 白银活跃",
            p if p >= 100 => "🥉 青铜成员",
            _ => "🌱 社群新人",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingVerification {
    pub id: String,
    pub bot_id: String,
    pub group_id: String,
    pub tg_chat_id: i64,
    pub tg_user_id: i64,
    pub verify_msg_id: i64,
    pub challenge_type: String,
    pub expected_answer: String,
    pub attempts: i64,
    pub max_attempts: i64,
    pub expires_at: i64,
    pub status: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterRule {
    pub id: String,
    pub group_id: String,
    pub name: String,
    pub pattern: String,
    pub is_regex: bool,
    pub action: String, // delete | warn | mute | kick | ban
    pub mute_seconds: i64,
    pub reply_text: String,
    pub is_active: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointsLedger {
    pub id: String,
    pub group_id: String,
    pub tg_user_id: i64,
    pub delta: i64,
    pub balance_after: i64,
    pub source: String,
    pub remark: String,
    pub created_at: i64,
}

/// Ledger row enriched with the member's current profile, when available.
/// Names are not a historical snapshot and may change with Telegram profiles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointsLedgerRecord {
    pub id: String,
    pub group_id: String,
    pub tg_user_id: i64,
    pub delta: i64,
    pub balance_after: i64,
    pub source: String,
    pub remark: String,
    pub created_at: i64,
    pub username: String,
    pub first_name: String,
    pub last_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferralLog {
    pub id: String,
    pub group_id: String,
    pub referrer_tg_id: i64,
    pub invitee_tg_id: i64,
    pub reward_points: i64,
    pub status: String,
    pub created_at: i64,
}

// --- Points Mall & Redemptions (EchoWaveBot) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MallItem {
    pub id: String,
    pub group_id: String,
    pub title: String,
    pub description: String,
    pub cost_points: i64,
    pub stock: i64, // -1 = unlimited
    pub is_active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MallRedemption {
    pub id: String,
    pub item_id: String,
    pub item_title: String,
    pub group_id: String,
    pub tg_user_id: i64,
    pub display_name: String,
    pub cost_points: i64,
    pub redeem_code: String,
    pub status: String, // pending | used | cancelled
    pub used_by: String,
    pub used_at: Option<i64>,
    pub created_at: i64,
}

/// A committed redemption, or a business rejection that made no changes.
#[derive(Debug, Clone)]
pub enum MallRedeemOutcome {
    Success {
        redemption: MallRedemption,
        balance_after: i64,
        is_cdkey: bool,
        replayed: bool,
    },
    Unavailable,
    Insufficient { required: i64, balance: i64 },
}

// --- Upgraded Multi-Prize & Conditional Lottery ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequiredChat {
    pub chat_id: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub invite_link: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LotteryConditions {
    #[serde(default)]
    pub join_command: String, // Exact per-activity group enrollment command; empty disables.
    /// Optional per-activity announcement template; empty uses the group template.
    #[serde(default)]
    pub announcement_template: String,
    /// Optional per-lottery result announcement template; empty uses the group template.
    #[serde(default = "default_lottery_draw_announcement_template")]
    pub draw_announcement_template: String,
    #[serde(default)]
    pub lottery_mode: String, // basic | task | lotto | points | speech | speech_rank | invite_rank
    #[serde(default)]
    pub min_join_days: i64, // 最低入群天数
    #[serde(default)]
    pub min_messages: i64, // 最低发帖/发言数
    #[serde(default)]
    pub min_continuous_speech: i64, // 连续群内发言要求
    #[serde(default)]
    pub min_checkins: i64, // 最低累计签到次数
    #[serde(default)]
    pub min_invites: i64, // M7-03 群组邀请人数门槛
    #[serde(default)]
    pub require_username: bool, // M7-03 必须设置用户名
    #[serde(default)]
    pub forbid_admins: bool, // M7-04 禁止群管理员参与
    #[serde(default)]
    pub recheck_on_draw: bool, // M7-04 开奖瞬间二次复检（退群/取关自动递补）
    #[serde(default)]
    pub min_participants_to_draw: i64, // 达到多少人才允许/触发开奖
    #[serde(default)]
    pub required_chats: Vec<RequiredChat>, // 必须关注的频道或加入的群组
    #[serde(default)]
    pub sponsor: String, // 开奖赞助商（Telegram 用户名或数字 ID）
    #[serde(default)]
    pub require_service_feedback: bool,
    /// Existing activities keep inheriting the group blacklist for backwards
    /// compatibility. New activities can turn it off and use a local list.
    #[serde(default = "default_true")]
    pub use_group_silent_blacklist: bool,
    /// Per-activity blacklist snapshot/additions, as comma-separated Telegram
    /// user IDs. These IDs are always excluded for this activity.
    #[serde(default)]
    pub silent_blacklist_user_ids: String,
}

pub fn default_lottery_draw_announcement_template() -> String {
    "🎉 <b>开奖结果：{title}</b>\n\n👥 参与人数：<b>{total}</b> 人 · 🏆 中奖人数：<b>{winnerCount}</b> 人\n\n{winnersList}\n{sponsorLine}\n\n📩 中奖者请私聊本群机器人发送「中奖码」获取 15 分钟有效核销码；过期后可重新获取。\n🤝 赞助商或群管理员请在本群回复机器人消息发送「核销 1234」，或使用 <code>/hx 1234</code>。".into()
}

impl Default for LotteryConditions {
    fn default() -> Self {
        Self {
            join_command:String::new(),announcement_template:String::new(),
            draw_announcement_template:default_lottery_draw_announcement_template(),lottery_mode:String::new(),
            min_join_days:0,min_messages:0,min_continuous_speech:0,min_checkins:0,min_invites:0,
            require_username:false,forbid_admins:false,recheck_on_draw:false,min_participants_to_draw:0,
            required_chats:Vec::new(),sponsor:String::new(),require_service_feedback:false,
            use_group_silent_blacklist:true,silent_blacklist_user_ids:String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LotteryPrize {
    pub id: String,
    pub lottery_id: String,
    pub name: String,
    pub quantity: i64,
    pub sort_order: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lottery {
    pub id: String,
    pub bot_id: String,
    pub group_id: String,
    pub tg_chat_id: i64,
    pub tg_message_id: i64,
    pub title: String,
    pub description: String,
    pub prize: String, // Primary / fallback prize name
    pub winner_count: i64,
    pub cost_points: i64,
    pub min_points: i64,
    pub draw_type: String, // time | count | manual
    pub draw_at: Option<i64>,
    pub max_participants: Option<i64>,
    #[serde(default)]
    pub conditions: LotteryConditions,
    #[serde(default)]
    pub prizes: Vec<LotteryPrize>,
    pub status: String, // active | drawn | cancelled
    pub created_by: String,
    pub created_at: i64,
    pub drawn_at: Option<i64>,
    #[serde(default)]
    pub participant_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LotteryEntry {
    pub id: String,
    pub lottery_id: String,
    pub tg_user_id: i64,
    pub username: String,
    pub display_name: String,
    pub is_winner: bool,
    #[serde(default)]
    pub prize_name: String,
    #[serde(default)]
    pub redeem_code: String,
    #[serde(default)]
    pub redeem_status: String, // "" | pending | used
    #[serde(default)]
    pub redeemed_by: String,
    pub redeemed_at: Option<i64>,
    #[serde(default)]
    pub redeem_code_expires_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceFeedbackCase {
    pub id:String,pub group_id:String,pub bot_id:String,pub tg_chat_id:i64,pub tg_user_id:i64,
    pub display_name:String,pub source_type:String,pub source_id:String,pub service_name:String,pub service_provider:String,
    pub due_at:i64,pub status:String,pub notice_sent_at:Option<i64>,pub penalty_applied_at:Option<i64>,pub created_at:i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceFeedbackReport {
    pub id:String,pub case_id:String,pub group_id:String,pub bot_id:String,pub tg_user_id:i64,
    pub satisfaction_rating:i64,pub service_quality_rating:i64,pub staff_quality_rating:i64,pub report_text:String,pub created_at:i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceFeedbackSession {
    pub bot_id:String,pub group_id:String,pub tg_user_id:i64,pub case_id:String,pub satisfaction_rating:Option<i64>,
    pub service_quality_rating:Option<i64>,pub staff_quality_rating:Option<i64>,pub updated_at:i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledJob {
    pub id: String,
    pub job_type: String,
    pub payload_json: String,
    pub run_at: i64,
    pub status: String,
    pub last_error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BroadcastTask {
    pub id: String,
    pub bot_id: String,
    pub created_by: String,
    pub content: String,
    pub parse_mode: String,
    pub target_group_ids: Vec<String>,
    pub topic_id: Option<i64>,
    pub status: String,
    pub sent_count: i64,
    pub failed_count: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLog {
    pub id: String,
    pub user_id: Option<String>,
    pub username: String,
    pub action: String,
    pub target_type: String,
    pub target_id: String,
    pub detail: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardStats {
    pub total_bots: i64,
    pub active_bots: i64,
    pub total_groups: i64,
    pub total_members: i64,
    pub total_points_issued: i64,
    pub active_lotteries: i64,
    pub pending_verifications: i64,
    pub total_users: i64,
}

#[cfg(test)]
mod points_level_tests {
    use super::*;

    #[test]
    fn legacy_settings_receive_safe_defaults_and_levels_track_current_balance() {
        let old: GroupSettings = serde_json::from_str("{}").unwrap();
        assert!(!old.telegram_level_tags_enabled);
        assert!(old.validate_points_levels().is_ok());
        assert_eq!(old.point_level(99).label, "社群新人");
        assert_eq!(old.point_level(99).points_to_next, 1);
        assert_eq!(old.point_level(100).label, "青铜成员");
        assert_eq!(old.point_level(100).points_to_next, 200);
        assert_eq!(old.point_level(99).label, "社群新人", "spending can downgrade");
        assert_eq!(old.point_level(i64::MAX).next_label, None);
        assert_eq!(old.point_level(i64::MAX).points_to_next, 0);
        assert_eq!(old.point_level(-1).label, "社群新人");
    }

    #[test]
    fn custom_levels_validate_unique_safe_labels_and_strict_thresholds() {
        let mut settings = GroupSettings::default();
        settings.points_levels = vec![PointsLevel { label:"起点".into(), min_points:0 },
            PointsLevel { label:"Level 2".into(), min_points:5 }];
        assert!(settings.validate_points_levels().is_ok());
        assert_eq!(settings.point_level(5).label, "Level 2");
        assert_eq!(settings.point_level(4).next_label.as_deref(), Some("Level 2"));
        for label in ["", " ", "起点", "😀", "<b>x</b>", "a\n", "01234567890123456"] {
            settings.points_levels[1].label = label.into();
            assert!(settings.validate_points_levels().is_err(), "{label}");
        }
        settings.points_levels[1].label = "高阶".into();
        for threshold in [-1, 0, 9_007_199_254_740_992] {
            settings.points_levels[1].min_points = threshold;
            assert!(settings.validate_points_levels().is_err());
        }
        settings.points_levels[1].min_points = 5;
        settings.points_levels[0].min_points = 1;
        assert!(settings.validate_points_levels().is_err());
        settings.points_levels.clear();
        assert!(settings.validate_points_levels().is_err());
        assert_eq!(settings.point_level(100).label, "青铜成员");
        settings.points_levels = (0..31).map(|n| PointsLevel { label:format!("等级{n}"), min_points:n }).collect();
        assert!(settings.validate_points_levels().is_err());
    }
}
