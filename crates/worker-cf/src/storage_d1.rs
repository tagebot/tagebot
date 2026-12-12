use async_trait::async_trait;
use send_wrapper::SendWrapper;
use serde::Deserialize;
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::models::*;
use tagebot_core::traits::StorageRepo;
use uuid::Uuid;
use wasm_bindgen::JsValue;
use worker::D1Database;

#[path = "isolation_queries.rs"]
mod isolation_queries;

pub struct D1Storage {
    db: SendWrapper<D1Database>,
}

impl D1Storage {
    pub fn new(db: D1Database) -> Self {
        Self {
            db: SendWrapper::new(db),
        }
    }

    fn jv_str(s: &str) -> JsValue {
        JsValue::from_str(s)
    }

    fn jv_i64(n: i64) -> JsValue {
        JsValue::from_f64(n as f64)
    }

    fn jv_opt_str(s: &Option<String>) -> JsValue {
        match s {
            Some(v) => JsValue::from_str(v),
            None => JsValue::NULL,
        }
    }

    fn jv_opt_i64(n: Option<i64>) -> JsValue {
        match n {
            Some(v) => JsValue::from_f64(v as f64),
            None => JsValue::NULL,
        }
    }
}

fn d1_err(e: worker::Error) -> AppError {
    AppError::Storage(e.to_string())
}

#[derive(Deserialize)]
struct CountRow {
    cnt: i64,
}

#[derive(Deserialize)]
struct LoginIpRow {
    ip_address: String,
    failure_count: i64,
    window_started_at: i64,
    blocked_until: i64,
    manual_block: i64,
    reason: String,
    updated_at: i64,
}

impl From<LoginIpRow> for LoginIpSecurityState {
    fn from(r: LoginIpRow) -> Self {
        Self { ip_address: r.ip_address, failure_count: r.failure_count,
            window_started_at: r.window_started_at, blocked_until: r.blocked_until,
            manual_block: r.manual_block != 0, reason: r.reason, updated_at: r.updated_at }
    }
}

#[derive(Deserialize)]
struct IdRow { id: String }

#[derive(Deserialize)]
struct UserRow {
    id: String,
    username: String,
    password_hash: String,
    role: String,
    totp_secret: Option<String>,
    totp_enabled: i64,
    telegram_id: Option<i64>,
    is_active: i64,
    created_at: i64,
    updated_at: i64,
}

impl From<UserRow> for User {
    fn from(r: UserRow) -> Self {
        Self {
            id: r.id,
            username: r.username,
            password_hash: r.password_hash,
            role: r.role,
            totp_secret: r.totp_secret,
            totp_enabled: r.totp_enabled != 0,
            telegram_id: r.telegram_id,
            is_active: r.is_active != 0,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Deserialize)]
struct BotRow {
    id: String,
    owner_user_id: String,
    name: String,
    username: String,
    tg_bot_id: i64,
    token_encrypted: String,
    webhook_secret: String,
    webhook_url: String,
    mode: String,
    is_active: i64,
    last_error: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl From<BotRow> for BotRecord {
    fn from(r: BotRow) -> Self {
        Self {
            id: r.id,
            owner_user_id: r.owner_user_id,
            name: r.name,
            username: r.username,
            tg_bot_id: r.tg_bot_id,
            token_encrypted: r.token_encrypted,
            webhook_secret: r.webhook_secret,
            webhook_url: r.webhook_url,
            mode: r.mode,
            is_active: r.is_active != 0,
            last_error: r.last_error,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Deserialize)]
struct GroupRow {
    id: String,
    bot_id: String,
    tg_chat_id: i64,
    title: String,
    chat_type: String,
    is_forum: i64,
    is_active: i64,
    settings_json: String,
    created_at: i64,
    updated_at: i64,
}

impl From<GroupRow> for GroupRecord {
    fn from(r: GroupRow) -> Self {
        Self {
            id: r.id,
            bot_id: r.bot_id,
            tg_chat_id: r.tg_chat_id,
            title: r.title,
            chat_type: r.chat_type,
            is_forum: r.is_forum != 0,
            is_active: r.is_active != 0,
            settings: serde_json::from_str(&r.settings_json).unwrap_or_default(),
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Deserialize)]
struct MemberRow {
    id: String,
    group_id: String,
    tg_user_id: i64,
    username: String,
    first_name: String,
    last_name: String,
    points: i64,
    total_checkins: i64,
    checkin_streak: i64,
    last_checkin_date: String,
    warns_count: i64,
    is_whitelisted: i64,
    is_banned: i64,
    is_muted: i64,
    message_count: i64,
    last_points_msg_at: i64,
    daily_msg_points: i64,
    daily_msg_points_date: String,
    invited_by_tg_id: Option<i64>,
    custom_tag_ids_json: String,
    joined_at: i64,
    updated_at: i64,
}

impl From<MemberRow> for GroupMember {
    fn from(r: MemberRow) -> Self {
        Self {
            id: r.id,
            group_id: r.group_id,
            tg_user_id: r.tg_user_id,
            username: r.username,
            first_name: r.first_name,
            last_name: r.last_name,
            points: r.points,
            total_checkins: r.total_checkins,
            checkin_streak: r.checkin_streak,
            last_checkin_date: r.last_checkin_date,
            warns_count: r.warns_count,
            is_whitelisted: r.is_whitelisted != 0,
            is_banned: r.is_banned != 0,
            is_muted: r.is_muted != 0,
            message_count: r.message_count,
            last_points_msg_at: r.last_points_msg_at,
            daily_msg_points: r.daily_msg_points,
            daily_msg_points_date: r.daily_msg_points_date,
            invited_by_tg_id: r.invited_by_tg_id,
            custom_tag_ids: serde_json::from_str(&r.custom_tag_ids_json).unwrap_or_default(),
            joined_at: r.joined_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Deserialize)]
struct CheckinRecordRow {
    id: String,
    group_id: String,
    tg_user_id: i64,
    checkin_date: String,
    is_makeup: i64,
    points_earned: i64,
    created_at: i64,
}

impl From<CheckinRecordRow> for CheckinRecord {
    fn from(r: CheckinRecordRow) -> Self {
        Self {
            id: r.id,
            group_id: r.group_id,
            tg_user_id: r.tg_user_id,
            checkin_date: r.checkin_date,
            is_makeup: r.is_makeup != 0,
            points_earned: r.points_earned,
            created_at: r.created_at,
        }
    }
}

#[derive(Deserialize)]
struct DateOnlyRow {
    checkin_date: String,
}

#[derive(Deserialize)]
struct AutoReplyRow {
    id: String,
    group_id: String,
    keyword: String,
    match_type: String,
    reply_text: String,
    delete_trigger: i64,
    delete_after_secs: i64,
    cooldown_secs: i64,
    priority: i64,
    is_active: i64,
    created_at: i64,
}

impl From<AutoReplyRow> for AutoReplyRule {
    fn from(r: AutoReplyRow) -> Self {
        Self {
            id: r.id,
            group_id: r.group_id,
            keyword: r.keyword,
            match_type: r.match_type,
            reply_text: r.reply_text,
            delete_trigger: r.delete_trigger != 0,
            delete_after_secs: r.delete_after_secs,
            cooldown_secs: r.cooldown_secs,
            priority: r.priority,
            is_active: r.is_active != 0,
            created_at: r.created_at,
        }
    }
}

#[derive(Deserialize)]
struct InviteLinkRow {
    id: String,
    group_id: String,
    creator_tg_id: i64,
    creator_name: String,
    invite_url: String,
    name: String,
    creates_join_request: i64,
    uses_count: i64,
    is_revoked: i64,
    created_at: i64,
}

impl From<InviteLinkRow> for InviteLinkRecord {
    fn from(r: InviteLinkRow) -> Self {
        Self {
            id: r.id,
            group_id: r.group_id,
            creator_tg_id: r.creator_tg_id,
            creator_name: r.creator_name,
            invite_url: r.invite_url,
            name: r.name,
            creates_join_request: r.creates_join_request != 0,
            uses_count: r.uses_count,
            is_revoked: r.is_revoked != 0,
            created_at: r.created_at,
        }
    }
}

#[derive(Deserialize)]
struct FilterRow {
    id: String,
    group_id: String,
    name: String,
    pattern: String,
    is_regex: i64,
    action: String,
    mute_seconds: i64,
    reply_text: String,
    is_active: i64,
    created_at: i64,
}

impl From<FilterRow> for FilterRule {
    fn from(r: FilterRow) -> Self {
        Self {
            id: r.id,
            group_id: r.group_id,
            name: r.name,
            pattern: r.pattern,
            is_regex: r.is_regex != 0,
            action: r.action,
            mute_seconds: r.mute_seconds,
            reply_text: r.reply_text,
            is_active: r.is_active != 0,
            created_at: r.created_at,
        }
    }
}

#[derive(Deserialize)]
struct SettingsRow {
    value_json: String,
}

#[derive(Deserialize)]
struct MallItemRow {
    id: String,
    group_id: String,
    title: String,
    description: String,
    cost_points: i64,
    stock: i64,
    is_active: i64,
    created_at: i64,
    updated_at: i64,
}

impl From<MallItemRow> for MallItem {
    fn from(r: MallItemRow) -> Self {
        Self {
            id: r.id,
            group_id: r.group_id,
            title: r.title,
            description: r.description,
            cost_points: r.cost_points,
            stock: r.stock,
            is_active: r.is_active != 0,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Deserialize)]
struct LotteryRow {
    id: String,
    bot_id: String,
    group_id: String,
    tg_chat_id: i64,
    tg_message_id: i64,
    title: String,
    description: String,
    prize: String,
    winner_count: i64,
    cost_points: i64,
    min_points: i64,
    draw_type: String,
    draw_at: Option<i64>,
    max_participants: Option<i64>,
    #[serde(default)]
    conditions_json: String,
    status: String,
    created_by: String,
    created_at: i64,
    drawn_at: Option<i64>,
    #[serde(default)]
    participant_count: i64,
}

impl From<LotteryRow> for Lottery {
    fn from(r: LotteryRow) -> Self {
        Self {
            id: r.id,
            bot_id: r.bot_id,
            group_id: r.group_id,
            tg_chat_id: r.tg_chat_id,
            tg_message_id: r.tg_message_id,
            title: r.title,
            description: r.description,
            prize: r.prize,
            winner_count: r.winner_count,
            cost_points: r.cost_points,
            min_points: r.min_points,
            draw_type: r.draw_type,
            draw_at: r.draw_at,
            max_participants: r.max_participants,
            conditions: serde_json::from_str(&r.conditions_json).unwrap_or_default(),
            prizes: Vec::new(),
            status: r.status,
            created_by: r.created_by,
            created_at: r.created_at,
            drawn_at: r.drawn_at,
            participant_count: r.participant_count,
        }
    }
}

#[derive(Deserialize)]
struct LotteryEntryRow {
    id: String,
    lottery_id: String,
    tg_user_id: i64,
    username: String,
    display_name: String,
    is_winner: i64,
    #[serde(default)]
    prize_name: String,
    #[serde(default)]
    redeem_code: String,
    #[serde(default)]
    current_redeem_code: String,
    #[serde(default)]
    redeem_status: String,
    #[serde(default)]
    redeemed_by: String,
    #[serde(default)]
    redeemed_at: Option<i64>,
    #[serde(default)]
    redeem_code_expires_at: Option<i64>,
    created_at: i64,
}

impl From<LotteryEntryRow> for LotteryEntry {
    fn from(r: LotteryEntryRow) -> Self {
        Self {
            id: r.id,
            lottery_id: r.lottery_id,
            tg_user_id: r.tg_user_id,
            username: r.username,
            display_name: r.display_name,
            is_winner: r.is_winner != 0,
            prize_name: r.prize_name,
            redeem_code: if r.current_redeem_code.is_empty(){r.redeem_code}else{r.current_redeem_code},
            redeem_status: r.redeem_status,
            redeemed_by: r.redeemed_by,
            redeemed_at: r.redeemed_at,
            redeem_code_expires_at: r.redeem_code_expires_at,
            created_at: r.created_at,
        }
    }
}

#[derive(Deserialize)]
struct BroadcastRow {
    id: String,
    bot_id: String,
    created_by: String,
    content: String,
    parse_mode: String,
    target_group_ids_json: String,
    topic_id: Option<i64>,
    status: String,
    sent_count: i64,
    failed_count: i64,
    created_at: i64,
}

impl From<BroadcastRow> for BroadcastTask {
    fn from(r: BroadcastRow) -> Self {
        Self {
            id: r.id,
            bot_id: r.bot_id,
            created_by: r.created_by,
            content: r.content,
            parse_mode: r.parse_mode,
            target_group_ids: serde_json::from_str(&r.target_group_ids_json).unwrap_or_default(),
            topic_id: r.topic_id,
            status: r.status,
            sent_count: r.sent_count,
            failed_count: r.failed_count,
            created_at: r.created_at,
        }
    }
}

macro_rules! d1_exec {
    ($self:expr, $sql:expr, $params:expr) => {{
        let db = &$self.db;
        let sql = $sql;
        let params = $params;
        SendWrapper::new(async move {
            let stmt = db.prepare(sql).bind(&params).map_err(d1_err)?;
            stmt.run().await.map_err(d1_err)
        })
        .await
    }};
}

macro_rules! d1_first {
    ($self:expr, $sql:expr, $params:expr, $ty:ty) => {{
        let db = &$self.db;
        let sql = $sql;
        let params = $params;
        SendWrapper::new(async move {
            let stmt = db.prepare(sql).bind(&params).map_err(d1_err)?;
            stmt.first::<$ty>(None).await.map_err(d1_err)
        })
        .await
    }};
}

macro_rules! d1_all {
    ($self:expr, $sql:expr, $params:expr, $ty:ty) => {{
        let db = &$self.db;
        let sql = $sql;
        let params = $params;
        SendWrapper::new(async move {
            let stmt = db.prepare(sql).bind(&params).map_err(d1_err)?;
            let res = stmt.all().await.map_err(d1_err)?;
            res.results::<$ty>().map_err(d1_err)
        })
        .await
    }};
}

#[async_trait]
impl StorageRepo for D1Storage {
    async fn get_curfew_state(&self, chat:i64)->AppResult<Option<CurfewState>> {
        d1_first!(self,"SELECT * FROM group_curfew_state WHERE tg_chat_id=?",vec![Self::jv_i64(chat)],CurfewState)
    }
    async fn claim_curfew(&self, group:&str, bot:&str, chat:i64, token:&str, now:i64)->AppResult<bool> {
        d1_exec!(self,"INSERT INTO group_curfew_state(tg_chat_id,group_id,bot_id,lease_token,lease_until) VALUES(?,?,?,?,?) ON CONFLICT(tg_chat_id) DO UPDATE SET original_json=CASE WHEN group_id=excluded.group_id THEN original_json ELSE '' END, applied_json=CASE WHEN group_id=excluded.group_id THEN applied_json ELSE '' END, override_value=CASE WHEN group_id=excluded.group_id THEN override_value ELSE NULL END, override_until=CASE WHEN group_id=excluded.group_id THEN override_until ELSE NULL END, group_id=excluded.group_id, bot_id=excluded.bot_id, lease_token=excluded.lease_token,lease_until=excluded.lease_until WHERE lease_until<=? AND (phase='off' OR (group_id=excluded.group_id AND bot_id=excluded.bot_id))",vec![Self::jv_i64(chat),Self::jv_str(group),Self::jv_str(bot),Self::jv_str(token),Self::jv_i64(now+300),Self::jv_i64(now)])?;
        Ok(self.get_curfew_state(chat).await?.is_some_and(|s|s.lease_token==token))
    }
    async fn save_curfew_state(&self,s:&CurfewState)->AppResult<()> {
        d1_exec!(self,"UPDATE group_curfew_state SET phase=?,original_json=?,applied_json=?,override_value=?,override_until=?,last_error=? WHERE tg_chat_id=? AND lease_token=?",vec![Self::jv_str(&s.phase),Self::jv_str(&s.original_json),Self::jv_str(&s.applied_json),Self::jv_opt_i64(s.override_value),Self::jv_opt_i64(s.override_until),Self::jv_str(&s.last_error),Self::jv_i64(s.tg_chat_id),Self::jv_str(&s.lease_token)])?;
        if !self.get_curfew_state(s.tg_chat_id).await?.is_some_and(|v|v.lease_token==s.lease_token) { return Err(AppError::Conflict("宵禁操作锁已失效，请重试".into())); } Ok(())
    }
    async fn release_curfew(&self,chat:i64,token:&str)->AppResult<()> { d1_exec!(self,"UPDATE group_curfew_state SET lease_token='',lease_until=0 WHERE tg_chat_id=? AND lease_token=?",vec![Self::jv_i64(chat),Self::jv_str(token)])?; Ok(()) }
    async fn has_level_permission_whitelist(&self, group_id: &str, tg_user_id: i64) -> AppResult<bool> {
        let row = d1_first!(self, "SELECT COUNT(*) AS cnt FROM level_permission_whitelist WHERE group_id=? AND tg_user_id=?", vec![Self::jv_str(group_id),Self::jv_i64(tg_user_id)], CountRow)?;
        Ok(row.is_some_and(|r|r.cnt > 0))
    }
    async fn set_level_permission_whitelist(&self, group_id: &str, tg_user_id: i64, enabled: bool, now: i64) -> AppResult<()> {
        if enabled { d1_exec!(self, "INSERT INTO level_permission_whitelist(group_id,tg_user_id,created_at) VALUES(?,?,?) ON CONFLICT(group_id,tg_user_id) DO NOTHING", vec![Self::jv_str(group_id),Self::jv_i64(tg_user_id),Self::jv_i64(now)])?; }
        else { d1_exec!(self, "DELETE FROM level_permission_whitelist WHERE group_id=? AND tg_user_id=?", vec![Self::jv_str(group_id),Self::jv_i64(tg_user_id)])?; }
        Ok(())
    }
    async fn get_system_settings(&self) -> AppResult<SystemSettings> {
        let row = d1_first!(self, "SELECT value_json FROM system_settings WHERE key = 'global'", vec![], SettingsRow)?;
        Ok(row
            .and_then(|r| serde_json::from_str(&r.value_json).ok())
            .unwrap_or_default())
    }

    async fn save_system_settings(&self, settings: &SystemSettings) -> AppResult<()> {
        let val = serde_json::to_string(settings).unwrap_or_else(|_| "{}".into());
        d1_exec!(
            self,
            "INSERT INTO system_settings (key, value_json, updated_at) VALUES ('global', ?, ?) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            vec![Self::jv_str(&val), Self::jv_i64(chrono::Utc::now().timestamp())]
        )?;
        Ok(())
    }

    async fn get_login_ip_security(&self, ip: &str) -> AppResult<Option<LoginIpSecurityState>> {
        Ok(d1_first!(self, "SELECT * FROM login_ip_security WHERE ip_address=?", vec![Self::jv_str(ip)], LoginIpRow)?.map(Into::into))
    }

    async fn record_login_ip_failure(&self, ip: &str, now: i64, window: i64, max_failures: i64, ban: i64) -> AppResult<LoginIpSecurityState> {
        d1_exec!(self, "DELETE FROM login_captcha_challenges WHERE expires_at<=?", vec![Self::jv_i64(now)])?;
        d1_exec!(self, "DELETE FROM login_ip_security WHERE manual_block=0 AND updated_at<? AND blocked_until<?", vec![Self::jv_i64(now.saturating_sub(30*86400)),Self::jv_i64(now)])?;
        d1_exec!(self, "INSERT INTO login_ip_security(ip_address,failure_count,window_started_at,blocked_until,manual_block,reason,updated_at) VALUES(?,1,?,CASE WHEN ?<=1 THEN ?+? ELSE 0 END,0,'',?) ON CONFLICT(ip_address) DO UPDATE SET failure_count=CASE WHEN login_ip_security.window_started_at<=?-? THEN 1 ELSE login_ip_security.failure_count+1 END, window_started_at=CASE WHEN login_ip_security.window_started_at<=?-? THEN excluded.window_started_at ELSE login_ip_security.window_started_at END, blocked_until=CASE WHEN login_ip_security.manual_block=1 THEN login_ip_security.blocked_until WHEN login_ip_security.window_started_at<=?-? THEN CASE WHEN ?<=1 THEN ?+? ELSE 0 END WHEN login_ip_security.failure_count+1>=? THEN MAX(login_ip_security.blocked_until,?+?) ELSE login_ip_security.blocked_until END, updated_at=excluded.updated_at",
            vec![Self::jv_str(ip),Self::jv_i64(now),Self::jv_i64(max_failures),Self::jv_i64(now),Self::jv_i64(ban),Self::jv_i64(now),
                Self::jv_i64(now),Self::jv_i64(window),Self::jv_i64(now),Self::jv_i64(window),Self::jv_i64(now),Self::jv_i64(window),
                Self::jv_i64(max_failures),Self::jv_i64(now),Self::jv_i64(ban),Self::jv_i64(max_failures),Self::jv_i64(now),Self::jv_i64(ban)])?;
        self.get_login_ip_security(ip).await?.ok_or_else(|| AppError::Storage("Login IP state was not persisted".into()))
    }

    async fn clear_login_ip_failures(&self, ip: &str, _now: i64) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM login_ip_security WHERE ip_address=? AND manual_block=0", vec![Self::jv_str(ip)])?;
        Ok(())
    }

    async fn list_login_ip_security(&self, limit: i64) -> AppResult<Vec<LoginIpSecurityState>> {
        Ok(d1_all!(self, "SELECT * FROM login_ip_security ORDER BY manual_block DESC, blocked_until DESC, updated_at DESC LIMIT ?", vec![Self::jv_i64(limit.clamp(1,500))], LoginIpRow)?.into_iter().map(Into::into).collect())
    }

    async fn set_login_ip_block(&self, ip: &str, blocked: bool, reason: &str, now: i64) -> AppResult<()> {
        if blocked {
            d1_exec!(self, "INSERT INTO login_ip_security(ip_address,manual_block,reason,updated_at) VALUES(?,1,?,?) ON CONFLICT(ip_address) DO UPDATE SET manual_block=1,reason=excluded.reason,updated_at=excluded.updated_at", vec![Self::jv_str(ip),Self::jv_str(reason),Self::jv_i64(now)])?;
        } else {
            d1_exec!(self, "UPDATE login_ip_security SET manual_block=0,reason='',failure_count=0,window_started_at=0,blocked_until=0,updated_at=? WHERE ip_address=?", vec![Self::jv_i64(now),Self::jv_str(ip)])?;
        }
        Ok(())
    }

    async fn create_login_captcha(&self, challenge: &LoginCaptchaChallenge) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM login_captcha_challenges WHERE expires_at<=?", vec![Self::jv_i64(chrono::Utc::now().timestamp())])?;
        d1_exec!(self, "INSERT INTO login_captcha_challenges(id,ip_address,answer_hash,question,expires_at) VALUES(?,?,?,?,?)", vec![Self::jv_str(&challenge.id),Self::jv_str(&challenge.ip_address),Self::jv_str(&challenge.answer_hash),Self::jv_str(&challenge.question),Self::jv_i64(challenge.expires_at)])?;
        Ok(())
    }

    async fn get_active_login_captcha(&self, ip: &str, now: i64) -> AppResult<Option<LoginCaptchaChallenge>> {
        d1_first!(self, "SELECT id,ip_address,answer_hash,question,expires_at FROM login_captcha_challenges WHERE ip_address=? AND expires_at>? AND consumed_at IS NULL ORDER BY expires_at DESC LIMIT 1", vec![Self::jv_str(ip),Self::jv_i64(now)], LoginCaptchaChallenge)
    }

    async fn consume_login_captcha(&self, id: &str, ip: &str, answer_hash: &str, now: i64) -> AppResult<bool> {
        Ok(d1_first!(self, "UPDATE login_captcha_challenges SET consumed_at=? WHERE id=? AND ip_address=? AND answer_hash=? AND expires_at>? AND consumed_at IS NULL RETURNING id", vec![Self::jv_i64(now),Self::jv_str(id),Self::jv_str(ip),Self::jv_str(answer_hash),Self::jv_i64(now)], IdRow)?
            .is_some_and(|row| !row.id.is_empty()))
    }

    async fn create_telegram_login_ticket(&self, ticket: &TelegramLoginTicket) -> AppResult<()> {
        let now = chrono::Utc::now().timestamp();
        d1_exec!(self, "DELETE FROM telegram_login_tickets WHERE expires_at<=? OR consumed_at IS NOT NULL", vec![Self::jv_i64(now)])?;
        d1_exec!(self, "INSERT INTO telegram_login_tickets(token_hash,bot_id,group_id,telegram_id,expires_at,consumed_at) VALUES(?,?,?,?,?,NULL)", vec![Self::jv_str(&ticket.token_hash),Self::jv_str(&ticket.bot_id),Self::jv_str(&ticket.group_id),Self::jv_i64(ticket.telegram_id),Self::jv_i64(ticket.expires_at)])?;
        Ok(())
    }

    async fn get_telegram_login_ticket(&self, token_hash: &str, now: i64) -> AppResult<Option<TelegramLoginTicket>> {
        d1_first!(self, "SELECT * FROM telegram_login_tickets WHERE token_hash=? AND expires_at>? AND consumed_at IS NULL", vec![Self::jv_str(token_hash),Self::jv_i64(now)], TelegramLoginTicket)
    }

    async fn consume_telegram_login_ticket(&self, token_hash: &str, now: i64) -> AppResult<Option<TelegramLoginTicket>> {
        d1_first!(self, "UPDATE telegram_login_tickets SET consumed_at=? WHERE token_hash=? AND expires_at>? AND consumed_at IS NULL RETURNING token_hash,bot_id,group_id,telegram_id,expires_at,consumed_at", vec![Self::jv_i64(now),Self::jv_str(token_hash),Self::jv_i64(now)], TelegramLoginTicket)
    }

    async fn count_users(&self) -> AppResult<i64> {
        let row = d1_first!(self, "SELECT COUNT(*) as cnt FROM users", vec![], CountRow)?;
        Ok(row.map(|r| r.cnt).unwrap_or(0))
    }

    async fn create_user(&self, u: &User) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO users (id, username, password_hash, role, totp_secret, totp_enabled, telegram_id, is_active, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&u.id),
                Self::jv_str(&u.username),
                Self::jv_str(&u.password_hash),
                Self::jv_str(&u.role),
                Self::jv_opt_str(&u.totp_secret),
                Self::jv_i64(if u.totp_enabled { 1 } else { 0 }),
                Self::jv_opt_i64(u.telegram_id),
                Self::jv_i64(if u.is_active { 1 } else { 0 }),
                Self::jv_i64(u.created_at),
                Self::jv_i64(u.updated_at),
            ]
        )?;
        Ok(())
    }

    async fn get_user_by_id(&self, id: &str) -> AppResult<Option<User>> {
        let row = d1_first!(self, "SELECT * FROM users WHERE id = ?", vec![Self::jv_str(id)], UserRow)?;
        Ok(row.map(Into::into))
    }

    async fn get_user_by_username(&self, username: &str) -> AppResult<Option<User>> {
        let row = d1_first!(self, "SELECT * FROM users WHERE username = ?", vec![Self::jv_str(username)], UserRow)?;
        Ok(row.map(Into::into))
    }

    async fn get_user_by_telegram_id(&self, telegram_id: i64) -> AppResult<Option<User>> {
        let rows = d1_all!(self, "SELECT * FROM users WHERE telegram_id = ? ORDER BY created_at LIMIT 2", vec![Self::jv_i64(telegram_id)], UserRow)?;
        if rows.len() > 1 {
            return Err(AppError::Conflict("Telegram account is linked to more than one user; ask a super admin to resolve the duplicate".into()));
        }
        Ok(rows.into_iter().next().map(Into::into))
    }

    async fn list_users(&self) -> AppResult<Vec<User>> {
        let rows = d1_all!(self, "SELECT * FROM users ORDER BY created_at DESC", vec![], UserRow)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn update_user(&self, u: &User, expected_updated_at: i64) -> AppResult<()> {
        let result = d1_exec!(
            self,
            "UPDATE users SET password_hash=?, role=?, totp_secret=?, totp_enabled=?, telegram_id=?, is_active=?, updated_at=? WHERE id=? AND updated_at=?",
            vec![
                Self::jv_str(&u.password_hash),
                Self::jv_str(&u.role),
                Self::jv_opt_str(&u.totp_secret),
                Self::jv_i64(if u.totp_enabled { 1 } else { 0 }),
                Self::jv_opt_i64(u.telegram_id),
                Self::jv_i64(if u.is_active { 1 } else { 0 }),
                Self::jv_i64(u.updated_at),
                Self::jv_str(&u.id),
                Self::jv_i64(expected_updated_at),
            ]
        )?;
        if result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) != 1 {
            return Err(AppError::Conflict("Account changed; reload and retry".into()));
        }
        Ok(())
    }

    async fn delete_user(&self, id: &str) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM users WHERE id = ?", vec![Self::jv_str(id)])?;
        Ok(())
    }

    async fn list_group_access_grants(&self, user_id: &str) -> AppResult<Vec<GroupAccessGrant>> {
        d1_all!(self, "SELECT group_id,user_id,granted_by,created_at FROM group_access_grants WHERE user_id=? ORDER BY group_id", vec![Self::jv_str(user_id)], GroupAccessGrant)
    }
    async fn grant_group_access(&self, grant: &GroupAccessGrant) -> AppResult<()> {
        d1_exec!(self, "INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES(?,?,?,?) ON CONFLICT(group_id,user_id) DO NOTHING", vec![Self::jv_str(&grant.group_id),Self::jv_str(&grant.user_id),Self::jv_str(&grant.granted_by),Self::jv_i64(grant.created_at)])?;
        Ok(())
    }
    async fn revoke_group_access(&self, user_id: &str, group_id: &str) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM group_access_grants WHERE user_id=? AND group_id=?", vec![Self::jv_str(user_id),Self::jv_str(group_id)])?;
        Ok(())
    }
    async fn set_group_access_audited(&self, grant: &GroupAccessGrant, enabled: bool, audit: &AuditLog) -> AppResult<()> {
        let db = &self.db;
        let grant_sql = if enabled { "INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES(?,?,?,?) ON CONFLICT(group_id,user_id) DO NOTHING" } else { "DELETE FROM group_access_grants WHERE group_id=? AND user_id=?" };
        let mut params = vec![Self::jv_str(&grant.group_id),Self::jv_str(&grant.user_id)];
        if enabled { params.push(Self::jv_str(&grant.granted_by)); params.push(Self::jv_i64(grant.created_at)); }
        let audit_params = vec![Self::jv_str(&audit.id),Self::jv_opt_str(&audit.user_id),Self::jv_str(&audit.username),Self::jv_str(&audit.action),Self::jv_str(&audit.target_type),Self::jv_str(&audit.target_id),Self::jv_str(&audit.detail),Self::jv_i64(audit.created_at)];
        SendWrapper::new(async move {
            let change = db.prepare(grant_sql).bind(&params).map_err(d1_err)?;
            let log = db.prepare("INSERT INTO audit_logs(id,user_id,username,action,target_type,target_id,detail,created_at) VALUES(?,?,?,?,?,?,?,?)").bind(&audit_params).map_err(d1_err)?;
            db.batch(vec![change, log]).await.map_err(d1_err)?;
            Ok(())
        }).await
    }

    async fn list_telegram_group_access_requests(&self) -> AppResult<Vec<TelegramGroupAccessRequest>> {
        d1_all!(self, "SELECT group_id,tg_chat_id,telegram_id,telegram_username,display_name,status,requested_at,reviewed_by,reviewed_at FROM telegram_group_access_requests WHERE status='pending' ORDER BY requested_at", vec![], TelegramGroupAccessRequest)
    }

    async fn upsert_telegram_group_access_request(&self, request: &TelegramGroupAccessRequest) -> AppResult<()> {
        d1_exec!(self, "INSERT INTO telegram_group_access_requests(group_id,tg_chat_id,telegram_id,telegram_username,display_name,status,requested_at,reviewed_by,reviewed_at) VALUES(?,?,?,?,?,'pending',?,NULL,NULL) ON CONFLICT(group_id,telegram_id) DO UPDATE SET tg_chat_id=excluded.tg_chat_id,telegram_username=excluded.telegram_username,display_name=excluded.display_name,status='pending',requested_at=excluded.requested_at,reviewed_by=NULL,reviewed_at=NULL", vec![Self::jv_str(&request.group_id),Self::jv_i64(request.tg_chat_id),Self::jv_i64(request.telegram_id),Self::jv_str(&request.telegram_username),Self::jv_str(&request.display_name),Self::jv_i64(request.requested_at)])?;
        Ok(())
    }

    async fn review_telegram_group_access_request(
        &self, group_id: &str, telegram_id: i64, approved: bool, reviewer_id: &str,
        reviewed_at: i64, grant: Option<&GroupAccessGrant>, audit: &AuditLog,
    ) -> AppResult<bool> {
        let db = &self.db;
        let mut statements = Vec::new();
        if approved {
            let grant = grant.ok_or_else(|| AppError::BadRequest("Approval requires a group-scoped grant".into()))?;
            if grant.group_id != group_id { return Err(AppError::BadRequest("Grant group does not match request".into())); }
            statements.push(db.prepare("INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) SELECT ?,?,?,? WHERE EXISTS (SELECT 1 FROM telegram_group_access_requests WHERE group_id=? AND telegram_id=? AND status='pending') ON CONFLICT(group_id,user_id) DO NOTHING")
                .bind(&[Self::jv_str(&grant.group_id),Self::jv_str(&grant.user_id),Self::jv_str(&grant.granted_by),Self::jv_i64(grant.created_at),Self::jv_str(group_id),Self::jv_i64(telegram_id)]).map_err(d1_err)?);
        }
        statements.push(db.prepare("INSERT INTO audit_logs(id,user_id,username,action,target_type,target_id,detail,created_at) SELECT ?,?,?,?,?,?,?,? WHERE EXISTS (SELECT 1 FROM telegram_group_access_requests WHERE group_id=? AND telegram_id=? AND status='pending')")
            .bind(&[Self::jv_str(&audit.id),Self::jv_opt_str(&audit.user_id),Self::jv_str(&audit.username),Self::jv_str(&audit.action),Self::jv_str(&audit.target_type),Self::jv_str(&audit.target_id),Self::jv_str(&audit.detail),Self::jv_i64(audit.created_at),Self::jv_str(group_id),Self::jv_i64(telegram_id)]).map_err(d1_err)?);
        let status = if approved { "approved" } else { "rejected" };
        statements.push(db.prepare("UPDATE telegram_group_access_requests SET status=?,reviewed_by=?,reviewed_at=? WHERE group_id=? AND telegram_id=? AND status='pending'")
            .bind(&[Self::jv_str(status),Self::jv_str(reviewer_id),Self::jv_i64(reviewed_at),Self::jv_str(group_id),Self::jv_i64(telegram_id)]).map_err(d1_err)?);
        let update_index = statements.len() - 1;
        let results = SendWrapper::new(async move { db.batch(statements).await.map_err(d1_err) }).await?;
        let changed = results.get(update_index)
            .and_then(|result| result.meta().ok().flatten())
            .and_then(|meta| meta.changes).unwrap_or(0);
        if changed != 1 { return Ok(false); }
        Ok(true)
    }

    async fn create_bot(&self, b: &BotRecord) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO bots (id, owner_user_id, name, username, tg_bot_id, token_encrypted, webhook_secret, webhook_url, mode, is_active, last_error, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&b.id),
                Self::jv_str(&b.owner_user_id),
                Self::jv_str(&b.name),
                Self::jv_str(&b.username),
                Self::jv_i64(b.tg_bot_id),
                Self::jv_str(&b.token_encrypted),
                Self::jv_str(&b.webhook_secret),
                Self::jv_str(&b.webhook_url),
                Self::jv_str(&b.mode),
                Self::jv_i64(if b.is_active { 1 } else { 0 }),
                Self::jv_opt_str(&b.last_error),
                Self::jv_i64(b.created_at),
                Self::jv_i64(b.updated_at),
            ]
        )?;
        Ok(())
    }

    async fn get_bot(&self, id: &str) -> AppResult<Option<BotRecord>> {
        let row = d1_first!(self, "SELECT * FROM bots WHERE id = ?", vec![Self::jv_str(id)], BotRow)?;
        Ok(row.map(Into::into))
    }

    async fn list_bots(&self, owner_user_id: Option<&str>) -> AppResult<Vec<BotRecord>> {
        let rows = if let Some(o) = owner_user_id {
            d1_all!(self, "SELECT * FROM bots WHERE EXISTS (SELECT 1 FROM groups g JOIN group_access_grants ga ON ga.group_id=g.id WHERE g.bot_id=bots.id AND ga.user_id = ?) ORDER BY created_at DESC", vec![Self::jv_str(o)], BotRow)?
        } else {
            d1_all!(self, "SELECT * FROM bots ORDER BY created_at DESC", vec![], BotRow)?
        };
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn update_bot(&self, b: &BotRecord) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE bots SET name=?, username=?, tg_bot_id=?, token_encrypted=?, webhook_url=?, mode=?, is_active=?, last_error=?, updated_at=? WHERE id=?",
            vec![
                Self::jv_str(&b.name),
                Self::jv_str(&b.username),
                Self::jv_i64(b.tg_bot_id),
                Self::jv_str(&b.token_encrypted),
                Self::jv_str(&b.webhook_url),
                Self::jv_str(&b.mode),
                Self::jv_i64(if b.is_active { 1 } else { 0 }),
                Self::jv_opt_str(&b.last_error),
                Self::jv_i64(b.updated_at),
                Self::jv_str(&b.id),
            ]
        )?;
        Ok(())
    }

    async fn set_bot_identity_if_unchanged(&self, id: &str, token_encrypted: &str, expected_tg_bot_id: i64, tg_bot_id: i64, username: &str, now: i64) -> AppResult<bool> {
        let result = d1_exec!(self,
            "UPDATE bots SET tg_bot_id=?, username=?, updated_at=CASE WHEN updated_at > ? THEN updated_at ELSE ? END WHERE id=? AND token_encrypted=? AND tg_bot_id=? AND NOT EXISTS (SELECT 1 FROM bots other WHERE other.tg_bot_id=? AND other.id<>?)",
            vec![Self::jv_i64(tg_bot_id), Self::jv_str(username), Self::jv_i64(now), Self::jv_i64(now),
                Self::jv_str(id), Self::jv_str(token_encrypted), Self::jv_i64(expected_tg_bot_id),
                Self::jv_i64(tg_bot_id), Self::jv_str(id)])?;
        Ok(result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) == 1)
    }

    async fn delete_bot(&self, id: &str) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM bots WHERE id = ?", vec![Self::jv_str(id)])?;
        Ok(())
    }

    async fn upsert_group(&self, g: &GroupRecord) -> AppResult<GroupRecord> {
        let settings_json = serde_json::to_string(&g.settings).unwrap_or_else(|_| "{}".into());
        d1_exec!(
            self,
            "INSERT INTO groups (id, bot_id, tg_chat_id, title, chat_type, is_forum, is_active, settings_json, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(bot_id, tg_chat_id) DO UPDATE SET title=excluded.title, chat_type=excluded.chat_type, is_forum=excluded.is_forum, updated_at=excluded.updated_at",
            vec![
                Self::jv_str(&g.id),
                Self::jv_str(&g.bot_id),
                Self::jv_i64(g.tg_chat_id),
                Self::jv_str(&g.title),
                Self::jv_str(&g.chat_type),
                Self::jv_i64(if g.is_forum { 1 } else { 0 }),
                Self::jv_i64(if g.is_active { 1 } else { 0 }),
                Self::jv_str(&settings_json),
                Self::jv_i64(g.created_at),
                Self::jv_i64(g.updated_at),
            ]
        )?;
        self.get_group_by_chat(&g.bot_id, g.tg_chat_id)
            .await?
            .ok_or_else(|| AppError::Storage("upsert_group reload failed".into()))
    }

    async fn set_group_membership(&self, bot_id: &str, tg_chat_id: i64, active: bool) -> AppResult<()> {
        d1_exec!(self, "UPDATE groups SET is_active=?, updated_at=? WHERE bot_id=? AND tg_chat_id=?",
            vec![Self::jv_i64(if active { 1 } else { 0 }), Self::jv_i64(chrono::Utc::now().timestamp()), Self::jv_str(bot_id), Self::jv_i64(tg_chat_id)])?;
        Ok(())
    }

    async fn migrate_group_chat(&self, bot_id: &str, old_chat_id: i64, new_chat_id: i64, now: i64) -> AppResult<bool> {
        if old_chat_id >= 0 || new_chat_id >= 0 || old_chat_id == new_chat_id {
            return Err(AppError::BadRequest("Invalid Telegram group migration IDs".into()));
        }
        let result = d1_exec!(self,
            "UPDATE groups SET tg_chat_id=?, chat_type='supergroup', updated_at=? WHERE bot_id=? AND tg_chat_id=? AND NOT EXISTS (SELECT 1 FROM groups target WHERE target.bot_id=? AND target.tg_chat_id=?)",
            vec![Self::jv_i64(new_chat_id), Self::jv_i64(now), Self::jv_str(bot_id), Self::jv_i64(old_chat_id), Self::jv_str(bot_id), Self::jv_i64(new_chat_id)])?;
        if result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) == 1 { return Ok(true); }
        if self.get_group_by_chat(bot_id, old_chat_id).await?.is_some()
            && self.get_group_by_chat(bot_id, new_chat_id).await?.is_some() {
            return Err(AppError::Conflict("Target chat already belongs to another group; manual reconciliation is required".into()));
        }
        Ok(false)
    }

    async fn get_group(&self, id: &str) -> AppResult<Option<GroupRecord>> {
        let row = d1_first!(self, "SELECT * FROM groups WHERE id = ?", vec![Self::jv_str(id)], GroupRow)?;
        Ok(row.map(Into::into))
    }

    async fn get_group_by_chat(&self, bot_id: &str, tg_chat_id: i64) -> AppResult<Option<GroupRecord>> {
        let row = d1_first!(
            self,
            "SELECT * FROM groups WHERE bot_id = ? AND tg_chat_id = ?",
            vec![Self::jv_str(bot_id), Self::jv_i64(tg_chat_id)],
            GroupRow
        )?;
        Ok(row.map(Into::into))
    }

    async fn list_groups(&self, bot_id: Option<&str>, owner_user_id: Option<&str>) -> AppResult<Vec<GroupRecord>> {
        let rows = match (bot_id, owner_user_id) {
            (Some(bid), Some(owner)) => d1_all!(self, isolation_queries::GROUPS_BY_BOT_AND_OWNER, vec![Self::jv_str(bid), Self::jv_str(owner)], GroupRow)?,
            (Some(bid), None) => d1_all!(self, isolation_queries::GROUPS_BY_BOT, vec![Self::jv_str(bid)], GroupRow)?,
            (None, Some(owner)) => d1_all!(
                self,
                "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=g.id AND ga.user_id = ?) ORDER BY g.updated_at DESC",
                vec![Self::jv_str(owner)],
                GroupRow
            )?,
            (None, None) => d1_all!(self, isolation_queries::GROUPS_ALL, vec![], GroupRow)?,
        };
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_bot_groups_page(&self, bot_id: &str, offset: i64, limit: i64) -> AppResult<Vec<GroupRecord>> {
        let rows = d1_all!(self, "SELECT * FROM groups WHERE bot_id=? AND is_active=1 AND COALESCE(json_extract(settings_json,'$.removed_from_management'),0)=0 ORDER BY id ASC LIMIT ? OFFSET ?",
            vec![Self::jv_str(bot_id), Self::jv_i64(limit.clamp(1, 21)), Self::jv_i64(offset.max(0))], GroupRow)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn set_group_removed(&self, bot_id: &str, group_id: &str, removed: bool) -> AppResult<bool> {
        let result = d1_exec!(self, "UPDATE groups SET settings_json=json_set(settings_json,'$.removed_from_management',json(?)), updated_at=? WHERE id=? AND bot_id=? AND (?=0 OR chat_type='channel' OR is_active=0)",
            vec![Self::jv_str(if removed { "true" } else { "false" }), Self::jv_i64(chrono::Utc::now().timestamp()), Self::jv_str(group_id), Self::jv_str(bot_id), Self::jv_i64(i64::from(removed))])?;
        Ok(result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) == 1)
    }

    async fn update_group_settings(&self, group_id: &str, settings: &GroupSettings) -> AppResult<()> {
        let settings_json = serde_json::to_string(settings).unwrap_or_else(|_| "{}".into());
        let result = d1_exec!(
            self,
            "UPDATE groups SET settings_json = ?, updated_at = ? WHERE id = ? AND COALESCE(json_extract(settings_json,'$.removed_from_management'),0)=0",
            vec![
                Self::jv_str(&settings_json),
                Self::jv_i64(chrono::Utc::now().timestamp()),
                Self::jv_str(group_id),
            ]
        )?;
        if result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) == 0 {
            return Err(AppError::Conflict("群组已移除或不存在".into()));
        }
        Ok(())
    }

    async fn set_group_bool_setting(&self, bot_id: &str, group_id: &str, key: &str, enabled: bool) -> AppResult<bool> {
        let path = match key {
            "verify_enabled" => "$.verify_enabled",
            "block_links" => "$.block_links",
            "block_forwards" => "$.block_forwards",
            "checkin_enabled" => "$.checkin_enabled",
            _ => return Err(AppError::BadRequest("不支持的群组设置".into())),
        };
        let result = d1_exec!(self,
            "UPDATE groups SET settings_json=json_set(settings_json, ?, json(?)), updated_at=? WHERE id=? AND bot_id=? AND is_active=1 AND COALESCE(json_extract(settings_json,'$.removed_from_management'),0)=0",
            vec![Self::jv_str(path), Self::jv_str(if enabled { "true" } else { "false" }),
                 Self::jv_i64(chrono::Utc::now().timestamp()), Self::jv_str(group_id), Self::jv_str(bot_id)])?;
        Ok(result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) == 1)
    }

    async fn upsert_member(&self, m: &GroupMember) -> AppResult<GroupMember> {
        d1_exec!(
            self,
            "INSERT INTO group_members (id, group_id, tg_user_id, username, first_name, last_name, points, total_checkins, checkin_streak, last_checkin_date, warns_count, is_whitelisted, is_banned, is_muted, message_count, last_points_msg_at, daily_msg_points, daily_msg_points_date, invited_by_tg_id, custom_tag_ids_json, joined_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(group_id, tg_user_id) DO UPDATE SET username=excluded.username, first_name=excluded.first_name, last_name=excluded.last_name, updated_at=excluded.updated_at",
            vec![
                Self::jv_str(&m.id),
                Self::jv_str(&m.group_id),
                Self::jv_i64(m.tg_user_id),
                Self::jv_str(&m.username),
                Self::jv_str(&m.first_name),
                Self::jv_str(&m.last_name),
                Self::jv_i64(0),
                Self::jv_i64(m.total_checkins),
                Self::jv_i64(m.checkin_streak),
                Self::jv_str(&m.last_checkin_date),
                Self::jv_i64(m.warns_count),
                Self::jv_i64(if m.is_whitelisted { 1 } else { 0 }),
                Self::jv_i64(if m.is_banned { 1 } else { 0 }),
                Self::jv_i64(if m.is_muted { 1 } else { 0 }),
                Self::jv_i64(m.message_count),
                Self::jv_i64(m.last_points_msg_at),
                Self::jv_i64(m.daily_msg_points),
                Self::jv_str(&m.daily_msg_points_date),
                Self::jv_opt_i64(m.invited_by_tg_id),
                Self::jv_str(&serde_json::to_string(&m.custom_tag_ids).unwrap_or_else(|_| "[]".into())),
                Self::jv_i64(m.joined_at),
                Self::jv_i64(m.updated_at),
            ]
        )?;
        self.get_member(&m.group_id, m.tg_user_id)
            .await?
            .ok_or_else(|| AppError::Storage("upsert_member reload failed".into()))
    }

    async fn get_member(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<GroupMember>> {
        let row = d1_first!(
            self,
            "SELECT * FROM group_members WHERE group_id = ? AND tg_user_id = ?",
            vec![Self::jv_str(group_id), Self::jv_i64(tg_user_id)],
            MemberRow
        )?;
        Ok(row.map(Into::into))
    }

    async fn list_members(&self, group_id: &str, search: Option<&str>, limit: i64, offset: i64) -> AppResult<Vec<GroupMember>> {
        let rows = if let Some(s) = search.filter(|v| !v.trim().is_empty()) {
            let pat = format!("%{}%", s.trim());
            d1_all!(
                self,
                "SELECT * FROM group_members WHERE group_id = ? AND (username LIKE ? OR first_name LIKE ? OR CAST(tg_user_id AS TEXT) LIKE ?) ORDER BY points DESC LIMIT ? OFFSET ?",
                vec![
                    Self::jv_str(group_id),
                    Self::jv_str(&pat),
                    Self::jv_str(&pat),
                    Self::jv_str(&pat),
                    Self::jv_i64(limit),
                    Self::jv_i64(offset),
                ],
                MemberRow
            )?
        } else {
            d1_all!(
                self,
                "SELECT * FROM group_members WHERE group_id = ? ORDER BY points DESC LIMIT ? OFFSET ?",
                vec![Self::jv_str(group_id), Self::jv_i64(limit), Self::jv_i64(offset)],
                MemberRow
            )?
        };
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn top_members(&self, group_id: &str, limit: i64) -> AppResult<Vec<GroupMember>> {
        let rows = d1_all!(
            self,
            "SELECT * FROM group_members WHERE group_id = ? ORDER BY points DESC LIMIT ?",
            vec![Self::jv_str(group_id), Self::jv_i64(limit)],
            MemberRow
        )?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn top_checkin_streak_members(&self, group_id: &str, limit: i64, offset: i64) -> AppResult<(Vec<GroupMember>, i64)> {
        let total = d1_first!(
            self,
            "SELECT COUNT(*) as cnt FROM group_members WHERE group_id = ? AND checkin_streak > 0",
            vec![Self::jv_str(group_id)],
            CountRow
        )?
        .map(|r| r.cnt)
        .unwrap_or(0);
        let rows = d1_all!(
            self,
            "SELECT * FROM group_members WHERE group_id = ? AND checkin_streak > 0 ORDER BY checkin_streak DESC, total_checkins DESC, points DESC LIMIT ? OFFSET ?",
            vec![Self::jv_str(group_id), Self::jv_i64(limit), Self::jv_i64(offset)],
            MemberRow
        )?;
        Ok((rows.into_iter().map(Into::into).collect(), total))
    }

    async fn add_checkin_record(&self, rec: &CheckinRecord) -> AppResult<bool> {
        let res = d1_exec!(
            self,
            "INSERT OR IGNORE INTO checkin_records (id, group_id, tg_user_id, checkin_date, is_makeup, points_earned, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&rec.id),
                Self::jv_str(&rec.group_id),
                Self::jv_i64(rec.tg_user_id),
                Self::jv_str(&rec.checkin_date),
                Self::jv_i64(if rec.is_makeup { 1 } else { 0 }),
                Self::jv_i64(rec.points_earned),
                Self::jv_i64(rec.created_at),
            ]
        )?;
        Ok(res.meta().ok().flatten().and_then(|m| m.changes).unwrap_or(0) > 0)
    }

    async fn list_checkin_records_by_prefix(&self, group_id: &str, tg_user_id: i64, ym_prefix: &str) -> AppResult<Vec<CheckinRecord>> {
        let pat = format!("{ym_prefix}%");
        let rows = d1_all!(
            self,
            "SELECT * FROM checkin_records WHERE group_id = ? AND tg_user_id = ? AND checkin_date LIKE ? ORDER BY checkin_date ASC",
            vec![Self::jv_str(group_id), Self::jv_i64(tg_user_id), Self::jv_str(&pat)],
            CheckinRecordRow
        )?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn list_recent_checkin_dates(&self, group_id: &str, tg_user_id: i64, limit: i64) -> AppResult<Vec<String>> {
        let rows = d1_all!(
            self,
            "SELECT checkin_date FROM checkin_records WHERE group_id = ? AND tg_user_id = ? ORDER BY checkin_date DESC LIMIT ?",
            vec![Self::jv_str(group_id), Self::jv_i64(tg_user_id), Self::jv_i64(limit)],
            DateOnlyRow
        )?;
        Ok(rows.into_iter().map(|r| r.checkin_date).collect())
    }

    async fn update_member(&self, m: &GroupMember) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE group_members SET username=?, first_name=?, last_name=?, warns_count=?, is_whitelisted=?, is_banned=?, is_muted=?, custom_tag_ids_json=?, updated_at=? WHERE group_id=? AND tg_user_id=?",
            vec![
                Self::jv_str(&m.username),
                Self::jv_str(&m.first_name),
                Self::jv_str(&m.last_name),
                Self::jv_i64(m.warns_count),
                Self::jv_i64(if m.is_whitelisted { 1 } else { 0 }),
                Self::jv_i64(if m.is_banned { 1 } else { 0 }),
                Self::jv_i64(if m.is_muted { 1 } else { 0 }),
                Self::jv_str(&serde_json::to_string(&m.custom_tag_ids).unwrap_or_else(|_| "[]".into())),
                Self::jv_i64(m.updated_at),
                Self::jv_str(&m.group_id),
                Self::jv_i64(m.tg_user_id),
            ]
        )?;
        Ok(())
    }

    async fn set_member_custom_tag_ids(&self, group_id: &str, tg_user_id: i64, tag_ids: &[String]) -> AppResult<()> {
        let json = serde_json::to_string(tag_ids).map_err(|e| AppError::Storage(e.to_string()))?;
        let result = d1_exec!(self,
            "UPDATE group_members SET custom_tag_ids_json=?, updated_at=? WHERE group_id=? AND tg_user_id=?",
            vec![Self::jv_str(&json), Self::jv_i64(chrono::Utc::now().timestamp()), Self::jv_str(group_id), Self::jv_i64(tg_user_id)])?;
        if result.meta().ok().flatten().and_then(|m| m.changes).unwrap_or(0) == 0 {
            return Err(AppError::NotFound("群成员档案不存在".into()));
        }
        Ok(())
    }

    async fn create_verification(&self, v: &PendingVerification) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO pending_verifications (id, bot_id, group_id, tg_chat_id, tg_user_id, verify_msg_id, challenge_type, expected_answer, attempts, max_attempts, expires_at, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&v.id),
                Self::jv_str(&v.bot_id),
                Self::jv_str(&v.group_id),
                Self::jv_i64(v.tg_chat_id),
                Self::jv_i64(v.tg_user_id),
                Self::jv_i64(v.verify_msg_id),
                Self::jv_str(&v.challenge_type),
                Self::jv_str(&v.expected_answer),
                Self::jv_i64(v.attempts),
                Self::jv_i64(v.max_attempts),
                Self::jv_i64(v.expires_at),
                Self::jv_str(&v.status),
                Self::jv_i64(v.created_at),
            ]
        )?;
        Ok(())
    }

    async fn get_pending_verification(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<PendingVerification>> {
        d1_first!(
            self,
            "SELECT * FROM pending_verifications WHERE group_id = ? AND tg_user_id = ? AND status = 'pending' ORDER BY created_at DESC LIMIT 1",
            vec![Self::jv_str(group_id), Self::jv_i64(tg_user_id)],
            PendingVerification
        )
    }

    async fn get_verification_by_id(&self, id: &str) -> AppResult<Option<PendingVerification>> {
        d1_first!(
            self,
            "SELECT * FROM pending_verifications WHERE id = ?",
            vec![Self::jv_str(id)],
            PendingVerification
        )
    }

    async fn update_verification(&self, v: &PendingVerification) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE pending_verifications SET attempts=?, status=? WHERE id=?",
            vec![Self::jv_i64(v.attempts), Self::jv_str(&v.status), Self::jv_str(&v.id)]
        )?;
        Ok(())
    }

    async fn create_filter_rule(&self, r: &FilterRule) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO filter_rules (id, group_id, name, pattern, is_regex, action, mute_seconds, reply_text, is_active, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&r.id),
                Self::jv_str(&r.group_id),
                Self::jv_str(&r.name),
                Self::jv_str(&r.pattern),
                Self::jv_i64(if r.is_regex { 1 } else { 0 }),
                Self::jv_str(&r.action),
                Self::jv_i64(r.mute_seconds),
                Self::jv_str(&r.reply_text),
                Self::jv_i64(if r.is_active { 1 } else { 0 }),
                Self::jv_i64(r.created_at),
            ]
        )?;
        Ok(())
    }

    async fn list_filter_rules(&self, group_id: &str) -> AppResult<Vec<FilterRule>> {
        let rows = d1_all!(
            self,
            "SELECT * FROM filter_rules WHERE group_id = ? ORDER BY created_at DESC",
            vec![Self::jv_str(group_id)],
            FilterRow
        )?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn delete_filter_rule(&self, id: &str) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM filter_rules WHERE id = ?", vec![Self::jv_str(id)])?;
        Ok(())
    }

    async fn add_warn_record(&self, group_id: &str, tg_user_id: i64, reason: &str, operator: &str, now: i64) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO member_warns (id, group_id, tg_user_id, reason, operator_name, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&Uuid::new_v4().to_string()),
                Self::jv_str(group_id),
                Self::jv_i64(tg_user_id),
                Self::jv_str(reason),
                Self::jv_str(operator),
                Self::jv_i64(now),
            ]
        )?;
        Ok(())
    }

    async fn create_auto_reply(&self, r: &AutoReplyRule) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO auto_reply_rules (id, group_id, keyword, match_type, reply_text, delete_trigger, delete_after_secs, cooldown_secs, priority, is_active, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&r.id),
                Self::jv_str(&r.group_id),
                Self::jv_str(&r.keyword),
                Self::jv_str(&r.match_type),
                Self::jv_str(&r.reply_text),
                Self::jv_i64(if r.delete_trigger { 1 } else { 0 }),
                Self::jv_i64(r.delete_after_secs),
                Self::jv_i64(r.cooldown_secs),
                Self::jv_i64(r.priority),
                Self::jv_i64(if r.is_active { 1 } else { 0 }),
                Self::jv_i64(r.created_at),
            ]
        )?;
        Ok(())
    }

    async fn list_auto_replies(&self, group_id: &str) -> AppResult<Vec<AutoReplyRule>> {
        let rows = d1_all!(
            self,
            "SELECT * FROM auto_reply_rules WHERE group_id = ? ORDER BY priority DESC, created_at DESC",
            vec![Self::jv_str(group_id)],
            AutoReplyRow
        )?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn update_auto_reply(&self, r: &AutoReplyRule) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE auto_reply_rules SET keyword = ?, match_type = ?, reply_text = ?, delete_trigger = ?, delete_after_secs = ?, priority = ? WHERE id = ? AND group_id = ?",
            vec![
                Self::jv_str(&r.keyword),
                Self::jv_str(&r.match_type),
                Self::jv_str(&r.reply_text),
                Self::jv_i64(if r.delete_trigger { 1 } else { 0 }),
                Self::jv_i64(r.delete_after_secs),
                Self::jv_i64(r.priority),
                Self::jv_str(&r.id),
                Self::jv_str(&r.group_id),
            ]
        )?;
        Ok(())
    }

    async fn delete_auto_reply(&self, id: &str) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM auto_reply_rules WHERE id = ?", vec![Self::jv_str(id)])?;
        Ok(())
    }

    async fn add_report_log(&self, log: &ReportLog) -> AppResult<i64> {
        d1_exec!(
            self,
            "INSERT OR IGNORE INTO report_logs (id, group_id, tg_chat_id, target_msg_id, target_user_id, reporter_user_id, reason, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&log.id),
                Self::jv_str(&log.group_id),
                Self::jv_i64(log.tg_chat_id),
                Self::jv_i64(log.target_msg_id),
                Self::jv_i64(log.target_user_id),
                Self::jv_i64(log.reporter_user_id),
                Self::jv_str(&log.reason),
                Self::jv_str(&log.status),
                Self::jv_i64(log.created_at),
            ]
        )?;
        let row = d1_first!(
            self,
            "SELECT COUNT(*) as cnt FROM report_logs WHERE group_id = ? AND target_msg_id = ?",
            vec![Self::jv_str(&log.group_id), Self::jv_i64(log.target_msg_id)],
            CountRow
        )?;
        Ok(row.map(|r| r.cnt).unwrap_or(1))
    }

    async fn atomic_adjust_points(&self, _entry: &PointsLedger) -> AppResult<i64> {
        // Do not fall back to separate balance/ledger writes on D1. The
        // transactional D1 implementation requires runtime verification.
        Err(AppError::Internal("D1 的积分事务暂不可用".into()))
    }

    async fn atomic_award_checkin(&self, _rec: &CheckinRecord, _today: &str, _yesterday: &str, _streak_bonus: i64, _max_streak_bonus: i64) -> AppResult<Option<(GroupMember, i64)>> {
        Err(AppError::Internal("D1 的签到事务暂不可用".into()))
    }

    async fn atomic_award_message_points(&self, _entry: &PointsLedger, _local_day: &str, _cooldown_secs: i64, _daily_cap: i64) -> AppResult<GroupMember> {
        Err(AppError::Internal("D1 的消息积分事务暂不可用".into()))
    }

    async fn add_points_ledger(&self, e: &PointsLedger) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&e.id),
                Self::jv_str(&e.group_id),
                Self::jv_i64(e.tg_user_id),
                Self::jv_i64(e.delta),
                Self::jv_i64(e.balance_after),
                Self::jv_str(&e.source),
                Self::jv_str(&e.remark),
                Self::jv_i64(e.created_at),
            ]
        )?;
        Ok(())
    }

    async fn list_points_ledger(&self, group_id: &str, tg_user_id: Option<i64>, limit: i64) -> AppResult<Vec<PointsLedgerRecord>> {
        if let Some(uid) = tg_user_id {
            d1_all!(
                self,
                "SELECT l.*, COALESCE(m.username, '') AS username, COALESCE(m.first_name, '') AS first_name, COALESCE(m.last_name, '') AS last_name FROM points_ledger l LEFT JOIN group_members m ON m.group_id = l.group_id AND m.tg_user_id = l.tg_user_id WHERE l.group_id = ? AND l.tg_user_id = ? ORDER BY l.created_at DESC LIMIT ?",
                vec![Self::jv_str(group_id), Self::jv_i64(uid), Self::jv_i64(limit)],
                PointsLedgerRecord
            )
        } else {
            d1_all!(
                self,
                "SELECT l.*, COALESCE(m.username, '') AS username, COALESCE(m.first_name, '') AS first_name, COALESCE(m.last_name, '') AS last_name FROM points_ledger l LEFT JOIN group_members m ON m.group_id = l.group_id AND m.tg_user_id = l.tg_user_id WHERE l.group_id = ? ORDER BY l.created_at DESC LIMIT ?",
                vec![Self::jv_str(group_id), Self::jv_i64(limit)],
                PointsLedgerRecord
            )
        }
    }

    async fn upsert_referral(&self, r: &ReferralLog) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT OR IGNORE INTO referral_logs (id, group_id, referrer_tg_id, invitee_tg_id, reward_points, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&r.id),
                Self::jv_str(&r.group_id),
                Self::jv_i64(r.referrer_tg_id),
                Self::jv_i64(r.invitee_tg_id),
                Self::jv_i64(r.reward_points),
                Self::jv_str(&r.status),
                Self::jv_i64(r.created_at),
            ]
        )?;
        Ok(())
    }

    async fn get_pending_referral(&self, group_id: &str, invitee_tg_id: i64) -> AppResult<Option<ReferralLog>> {
        d1_first!(
            self,
            "SELECT * FROM referral_logs WHERE group_id = ? AND invitee_tg_id = ? AND status = 'pending' LIMIT 1",
            vec![Self::jv_str(group_id), Self::jv_i64(invitee_tg_id)],
            ReferralLog
        )
    }

    async fn mark_referral_rewarded(&self, id: &str, reward_points: i64) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE referral_logs SET status='rewarded', reward_points=? WHERE id=?",
            vec![Self::jv_i64(reward_points), Self::jv_str(id)]
        )?;
        Ok(())
    }

    async fn create_mall_item(&self, item: &MallItem) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO mall_items (id, group_id, title, description, cost_points, stock, is_active, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&item.id),
                Self::jv_str(&item.group_id),
                Self::jv_str(&item.title),
                Self::jv_str(&item.description),
                Self::jv_i64(item.cost_points),
                Self::jv_i64(item.stock),
                Self::jv_i64(if item.is_active { 1 } else { 0 }),
                Self::jv_i64(item.created_at),
                Self::jv_i64(item.updated_at),
            ]
        )?;
        Ok(())
    }

    async fn get_mall_item(&self, id: &str) -> AppResult<Option<MallItem>> {
        let row = d1_first!(self, "SELECT * FROM mall_items WHERE id = ?", vec![Self::jv_str(id)], MallItemRow)?;
        Ok(row.map(Into::into))
    }

    async fn list_mall_items(&self, group_id: &str, active_only: bool) -> AppResult<Vec<MallItem>> {
        let rows = if active_only {
            d1_all!(self, "SELECT * FROM mall_items WHERE group_id = ? AND is_active = 1 ORDER BY created_at DESC", vec![Self::jv_str(group_id)], MallItemRow)?
        } else {
            d1_all!(self, "SELECT * FROM mall_items WHERE group_id = ? ORDER BY created_at DESC", vec![Self::jv_str(group_id)], MallItemRow)?
        };
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn update_mall_item(&self, item: &MallItem, expected: &MallItem) -> AppResult<()> {
        let result = d1_exec!(
            self,
            "UPDATE mall_items SET title=?, description=?, cost_points=?, stock=?, is_active=?, updated_at=? WHERE id=? AND group_id=? AND title=? AND description=? AND cost_points=? AND stock=? AND is_active=? AND updated_at=?",
            vec![
                Self::jv_str(&item.title),
                Self::jv_str(&item.description),
                Self::jv_i64(item.cost_points),
                Self::jv_i64(item.stock),
                Self::jv_i64(if item.is_active { 1 } else { 0 }),
                Self::jv_i64(item.updated_at),
                Self::jv_str(&item.id),
                Self::jv_str(&expected.group_id),
                Self::jv_str(&expected.title),
                Self::jv_str(&expected.description),
                Self::jv_i64(expected.cost_points),
                Self::jv_i64(expected.stock),
                Self::jv_i64(if expected.is_active { 1 } else { 0 }),
                Self::jv_i64(expected.updated_at),
            ]
        )?;
        if result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) != 1 {
            return Err(AppError::Conflict("商品已变更，请刷新后重试".into()));
        }
        Ok(())
    }

    async fn delete_mall_item(&self, id: &str) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM mall_items WHERE id = ?", vec![Self::jv_str(id)])?;
        Ok(())
    }

    async fn create_redemption(&self, r: &MallRedemption) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO mall_redemptions (id, item_id, item_title, group_id, tg_user_id, display_name, cost_points, redeem_code, status, used_by, used_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&r.id),
                Self::jv_str(&r.item_id),
                Self::jv_str(&r.item_title),
                Self::jv_str(&r.group_id),
                Self::jv_i64(r.tg_user_id),
                Self::jv_str(&r.display_name),
                Self::jv_i64(r.cost_points),
                Self::jv_str(&r.redeem_code),
                Self::jv_str(&r.status),
                Self::jv_str(&r.used_by),
                Self::jv_opt_i64(r.used_at),
                Self::jv_i64(r.created_at),
            ]
        )?;
        Ok(())
    }

    async fn get_redemption_by_code(&self, code: &str) -> AppResult<Option<MallRedemption>> {
        d1_first!(self, "SELECT * FROM mall_redemptions WHERE redeem_code = ?", vec![Self::jv_str(code)], MallRedemption)
    }

    async fn list_redemptions(&self, group_id: &str, limit: i64) -> AppResult<Vec<MallRedemption>> {
        d1_all!(self, "SELECT * FROM mall_redemptions WHERE group_id = ? ORDER BY created_at DESC LIMIT ?", vec![Self::jv_str(group_id), Self::jv_i64(limit)], MallRedemption)
    }

    async fn mark_redemption_used(&self, id: &str, used_by: &str, used_at: i64) -> AppResult<()> {
        d1_exec!(self, "UPDATE mall_redemptions SET status='used', used_by=?, used_at=? WHERE id=?", vec![Self::jv_str(used_by), Self::jv_i64(used_at), Self::jv_str(id)])?;
        Ok(())
    }

    async fn add_mall_cdkeys(&self, keys: &[MallCdKey]) -> AppResult<usize> {
        let mut inserted = 0usize;
        for k in keys {
            let res = d1_exec!(
                self,
                "INSERT INTO mall_cdkeys (id, item_id, group_id, code, status, claimed_by_tg_id, claimed_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Self::jv_str(&k.id),
                    Self::jv_str(&k.item_id),
                    Self::jv_str(&k.group_id),
                    Self::jv_str(&k.code),
                    Self::jv_str(&k.status),
                    Self::jv_opt_i64(k.claimed_by_tg_id),
                    Self::jv_opt_i64(k.claimed_at),
                    Self::jv_i64(k.created_at),
                ]
            )?;
            if res.meta().ok().flatten().and_then(|m| m.changes).unwrap_or(0) > 0 {
                inserted += 1;
            }
        }
        Ok(inserted)
    }

    async fn claim_available_cdkey(&self, item_id: &str, tg_user_id: i64, now: i64) -> AppResult<Option<MallCdKey>> {
        let Some(mut ck) = d1_first!(
            self,
            "SELECT * FROM mall_cdkeys WHERE item_id = ? AND status = 'available' ORDER BY created_at ASC LIMIT 1",
            vec![Self::jv_str(item_id)],
            MallCdKey
        )? else {
            return Ok(None);
        };
        let res = d1_exec!(
            self,
            "UPDATE mall_cdkeys SET status = 'claimed', claimed_by_tg_id = ?, claimed_at = ? WHERE id = ? AND status = 'available'",
            vec![Self::jv_i64(tg_user_id), Self::jv_i64(now), Self::jv_str(&ck.id)]
        )?;
        if res.meta().ok().flatten().and_then(|m| m.changes).unwrap_or(0) == 0 {
            return Ok(None);
        }
        ck.status = "claimed".into();
        ck.claimed_by_tg_id = Some(tg_user_id);
        ck.claimed_at = Some(now);
        Ok(Some(ck))
    }

    async fn count_available_cdkeys(&self, item_id: &str) -> AppResult<i64> {
        let row = d1_first!(
            self,
            "SELECT COUNT(*) as cnt FROM mall_cdkeys WHERE item_id = ? AND status = 'available'",
            vec![Self::jv_str(item_id)],
            CountRow
        )?;
        Ok(row.map(|r| r.cnt).unwrap_or(0))
    }

    async fn create_red_packet(&self, p: &RedPacket) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO red_packets (id, bot_id, group_id, tg_chat_id, tg_message_id, creator_tg_id, creator_name, packet_type, password, total_points, remaining_points, total_count, remaining_count, expires_at, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&p.id),
                Self::jv_str(&p.bot_id),
                Self::jv_str(&p.group_id),
                Self::jv_i64(p.tg_chat_id),
                Self::jv_i64(p.tg_message_id),
                Self::jv_i64(p.creator_tg_id),
                Self::jv_str(&p.creator_name),
                Self::jv_str(&p.packet_type),
                Self::jv_str(&p.password),
                Self::jv_i64(p.total_points),
                Self::jv_i64(p.remaining_points),
                Self::jv_i64(p.total_count),
                Self::jv_i64(p.remaining_count),
                Self::jv_i64(p.expires_at),
                Self::jv_str(&p.status),
                Self::jv_i64(p.created_at),
            ]
        )?;
        Ok(())
    }

    async fn get_red_packet(&self, id: &str) -> AppResult<Option<RedPacket>> {
        d1_first!(self, "SELECT * FROM red_packets WHERE id = ?", vec![Self::jv_str(id)], RedPacket)
    }

    async fn list_red_packets(&self, group_id: &str, limit: i64) -> AppResult<Vec<RedPacket>> {
        d1_all!(
            self,
            "SELECT * FROM red_packets WHERE group_id = ? ORDER BY created_at DESC LIMIT ?",
            vec![Self::jv_str(group_id), Self::jv_i64(limit)],
            RedPacket
        )
    }

    async fn update_red_packet(&self, p: &RedPacket) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE red_packets SET tg_message_id=?, remaining_points=?, remaining_count=?, status=? WHERE id=?",
            vec![
                Self::jv_i64(p.tg_message_id),
                Self::jv_i64(p.remaining_points),
                Self::jv_i64(p.remaining_count),
                Self::jv_str(&p.status),
                Self::jv_str(&p.id),
            ]
        )?;
        Ok(())
    }

    async fn claim_red_packet_atomic(&self, packet_id: &str, claim: &RedPacketClaim) -> AppResult<Option<RedPacket>> {
        let ins = d1_exec!(
            self,
            "INSERT OR IGNORE INTO red_packet_claims (id, packet_id, tg_user_id, display_name, amount, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&claim.id),
                Self::jv_str(packet_id),
                Self::jv_i64(claim.tg_user_id),
                Self::jv_str(&claim.display_name),
                Self::jv_i64(claim.amount),
                Self::jv_i64(claim.created_at),
            ]
        )?;
        if ins.meta().ok().flatten().and_then(|m| m.changes).unwrap_or(0) == 0 {
            return Ok(None);
        }
        let upd = d1_exec!(
            self,
            "UPDATE red_packets SET remaining_points = remaining_points - ?, remaining_count = remaining_count - 1, status = CASE WHEN remaining_count - 1 <= 0 THEN 'finished' ELSE 'active' END WHERE id = ? AND status = 'active' AND remaining_count > 0 AND remaining_points >= ?",
            vec![Self::jv_i64(claim.amount), Self::jv_str(packet_id), Self::jv_i64(claim.amount)]
        )?;
        if upd.meta().ok().flatten().and_then(|m| m.changes).unwrap_or(0) == 0 {
            let _ = d1_exec!(self, "DELETE FROM red_packet_claims WHERE id = ?", vec![Self::jv_str(&claim.id)]);
            return Ok(None);
        }
        self.get_red_packet(packet_id).await
    }

    async fn list_red_packet_claims(&self, packet_id: &str) -> AppResult<Vec<RedPacketClaim>> {
        d1_all!(self, "SELECT * FROM red_packet_claims WHERE packet_id = ? ORDER BY created_at ASC", vec![Self::jv_str(packet_id)], RedPacketClaim)
    }

    async fn get_user_streak(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<UserStreak>> {
        d1_first!(self, "SELECT * FROM user_streaks WHERE group_id = ? AND tg_user_id = ?", vec![Self::jv_str(group_id), Self::jv_i64(tg_user_id)], UserStreak)
    }

    async fn upsert_user_streak(&self, s: &UserStreak) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO user_streaks (group_id, tg_user_id, current_streak, max_streak, last_active_date, updated_at) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(group_id, tg_user_id) DO UPDATE SET current_streak=excluded.current_streak, max_streak=excluded.max_streak, last_active_date=excluded.last_active_date, updated_at=excluded.updated_at",
            vec![
                Self::jv_str(&s.group_id),
                Self::jv_i64(s.tg_user_id),
                Self::jv_i64(s.current_streak),
                Self::jv_i64(s.max_streak),
                Self::jv_str(&s.last_active_date),
                Self::jv_i64(s.updated_at),
            ]
        )?;
        Ok(())
    }

    async fn create_invite_link(&self, rec: &InviteLinkRecord) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT OR IGNORE INTO invite_links (id, group_id, creator_tg_id, creator_name, invite_url, name, creates_join_request, uses_count, is_revoked, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&rec.id),
                Self::jv_str(&rec.group_id),
                Self::jv_i64(rec.creator_tg_id),
                Self::jv_str(&rec.creator_name),
                Self::jv_str(&rec.invite_url),
                Self::jv_str(&rec.name),
                Self::jv_i64(if rec.creates_join_request { 1 } else { 0 }),
                Self::jv_i64(rec.uses_count),
                Self::jv_i64(if rec.is_revoked { 1 } else { 0 }),
                Self::jv_i64(rec.created_at),
            ]
        )?;
        Ok(())
    }

    async fn get_user_invite_link(&self, group_id: &str, creator_tg_id: i64) -> AppResult<Option<InviteLinkRecord>> {
        let row = d1_first!(
            self,
            "SELECT * FROM invite_links WHERE group_id = ? AND creator_tg_id = ? AND is_revoked = 0 ORDER BY created_at DESC LIMIT 1",
            vec![Self::jv_str(group_id), Self::jv_i64(creator_tg_id)],
            InviteLinkRow
        )?;
        Ok(row.map(Into::into))
    }

    async fn get_invite_link_by_url(&self, group_id: &str, invite_url: &str) -> AppResult<Option<InviteLinkRecord>> {
        let row = d1_first!(
            self,
            "SELECT * FROM invite_links WHERE group_id = ? AND invite_url = ? LIMIT 1",
            vec![Self::jv_str(group_id), Self::jv_str(invite_url)],
            InviteLinkRow
        )?;
        Ok(row.map(Into::into))
    }

    async fn increment_invite_link_uses(&self, id: &str) -> AppResult<()> {
        d1_exec!(self, "UPDATE invite_links SET uses_count = uses_count + 1 WHERE id = ?", vec![Self::jv_str(id)])?;
        Ok(())
    }

    async fn list_invite_links(&self, group_id: &str, limit: i64) -> AppResult<Vec<InviteLinkRecord>> {
        let rows = d1_all!(
            self,
            "SELECT * FROM invite_links WHERE group_id = ? ORDER BY uses_count DESC, created_at DESC LIMIT ?",
            vec![Self::jv_str(group_id), Self::jv_i64(limit)],
            InviteLinkRow
        )?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn create_lottery(&self, l: &Lottery) -> AppResult<()> {
        let cond_json = serde_json::to_string(&l.conditions).unwrap_or_else(|_| "{}".into());
        let command = tagebot_core::engine::lottery::normalize_join_command(&l.conditions.join_command)?;
        let result = d1_exec!(
            self,
            "INSERT INTO lotteries (id, bot_id, group_id, tg_chat_id, tg_message_id, title, description, prize, winner_count, cost_points, min_points, draw_type, draw_at, max_participants, conditions_json, status, created_by, created_at, drawn_at) SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ? WHERE ? <> 'active' OR ? = '' OR NOT EXISTS (SELECT 1 FROM lotteries WHERE group_id=? AND status='active' AND CASE WHEN substr(trim(COALESCE(json_extract(conditions_json,'$.join_command'),'')),1,1)='/' THEN lower(trim(json_extract(conditions_json,'$.join_command'))) ELSE trim(COALESCE(json_extract(conditions_json,'$.join_command'),'')) END=?)",
            vec![
                Self::jv_str(&l.id),
                Self::jv_str(&l.bot_id),
                Self::jv_str(&l.group_id),
                Self::jv_i64(l.tg_chat_id),
                Self::jv_i64(l.tg_message_id),
                Self::jv_str(&l.title),
                Self::jv_str(&l.description),
                Self::jv_str(&l.prize),
                Self::jv_i64(l.winner_count),
                Self::jv_i64(l.cost_points),
                Self::jv_i64(l.min_points),
                Self::jv_str(&l.draw_type),
                Self::jv_opt_i64(l.draw_at),
                Self::jv_opt_i64(l.max_participants),
                Self::jv_str(&cond_json),
                Self::jv_str(&l.status),
                Self::jv_str(&l.created_by),
                Self::jv_i64(l.created_at),
                Self::jv_opt_i64(l.drawn_at),
                Self::jv_str(&l.status), Self::jv_str(&command), Self::jv_str(&l.group_id), Self::jv_str(&command),
            ]
        )?;
        if result.meta().map_err(d1_err)?.and_then(|m| m.changes).unwrap_or(0) == 0 {
            return Err(AppError::Conflict("本群已有进行中的抽奖使用该口令".into()));
        }
        Ok(())
    }

    async fn get_lottery(&self, id: &str) -> AppResult<Option<Lottery>> {
        let row = d1_first!(
            self,
            "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l WHERE l.id = ?",
            vec![Self::jv_str(id)],
            LotteryRow
        )?;
        if let Some(r) = row {
            let mut l: Lottery = r.into();
            l.prizes = self.list_lottery_prizes(&l.id).await?;
            Ok(Some(l))
        } else {
            Ok(None)
        }
    }

    async fn list_lotteries(&self, group_id: Option<&str>, owner_user_id: Option<&str>) -> AppResult<Vec<Lottery>> {
        let rows = match (group_id, owner_user_id) {
            (Some(gid), Some(owner)) => d1_all!(
                self,
                isolation_queries::LOTTERIES_BY_GROUP_AND_OWNER,
                vec![Self::jv_str(gid), Self::jv_str(owner)],
                LotteryRow
            )?,
            (Some(gid), None) => d1_all!(
                self,
                "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l WHERE l.group_id = ? ORDER BY l.created_at DESC",
                vec![Self::jv_str(gid)],
                LotteryRow
            )?,
            (None, Some(owner)) => d1_all!(
                self,
                "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l INNER JOIN bots b ON l.bot_id = b.id WHERE EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=l.group_id AND ga.user_id = ?) ORDER BY l.created_at DESC",
                vec![Self::jv_str(owner)],
                LotteryRow
            )?,
            (None, None) => d1_all!(
                self,
                "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l ORDER BY l.created_at DESC",
                vec![],
                LotteryRow
            )?,
        };
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let mut l: Lottery = r.into();
            l.prizes = self.list_lottery_prizes(&l.id).await?;
            out.push(l);
        }
        Ok(out)
    }

    async fn update_lottery(&self, l: &Lottery) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE lotteries SET tg_message_id=?, winner_count=?, status=?, drawn_at=? WHERE id=?",
            vec![
                Self::jv_i64(l.tg_message_id),
                Self::jv_i64(l.winner_count),
                Self::jv_str(&l.status),
                Self::jv_opt_i64(l.drawn_at),
                Self::jv_str(&l.id),
            ]
        )?;
        Ok(())
    }

    async fn delete_lottery_if_inactive(&self, id: &str) -> AppResult<bool> {
        let db = &self.db;
        let statements = vec![
            db.prepare("DELETE FROM scheduled_jobs WHERE job_type='lottery_draw' AND json_extract(payload_json,'$.lottery_id')=? AND EXISTS (SELECT 1 FROM lotteries WHERE id=? AND status<>'active')")
                .bind(&[Self::jv_str(id), Self::jv_str(id)]).map_err(d1_err)?,
            db.prepare("DELETE FROM lottery_entries WHERE lottery_id=? AND EXISTS (SELECT 1 FROM lotteries WHERE id=? AND status<>'active')")
                .bind(&[Self::jv_str(id), Self::jv_str(id)]).map_err(d1_err)?,
            db.prepare("DELETE FROM lottery_prizes WHERE lottery_id=? AND EXISTS (SELECT 1 FROM lotteries WHERE id=? AND status<>'active')")
                .bind(&[Self::jv_str(id), Self::jv_str(id)]).map_err(d1_err)?,
            db.prepare("DELETE FROM lotteries WHERE id=? AND status<>'active'")
                .bind(&[Self::jv_str(id)]).map_err(d1_err)?,
        ];
        let results = SendWrapper::new(async move { db.batch(statements).await.map_err(d1_err) }).await?;
        let deleted = results.last()
            .and_then(|result| result.meta().ok().flatten())
            .and_then(|meta| meta.changes).unwrap_or(0) == 1;
        Ok(deleted)
    }

    async fn add_lottery_prize(&self, p: &LotteryPrize) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO lottery_prizes (id, lottery_id, name, quantity, sort_order, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&p.id),
                Self::jv_str(&p.lottery_id),
                Self::jv_str(&p.name),
                Self::jv_i64(p.quantity),
                Self::jv_i64(p.sort_order),
                Self::jv_i64(p.created_at),
            ]
        )?;
        Ok(())
    }

    async fn list_lottery_prizes(&self, lottery_id: &str) -> AppResult<Vec<LotteryPrize>> {
        d1_all!(
            self,
            "SELECT * FROM lottery_prizes WHERE lottery_id = ? ORDER BY sort_order ASC, created_at ASC",
            vec![Self::jv_str(lottery_id)],
            LotteryPrize
        )
    }

    async fn delete_lottery_prize(&self, prize_id: &str) -> AppResult<()> {
        d1_exec!(self, "DELETE FROM lottery_prizes WHERE id = ?", vec![Self::jv_str(prize_id)])?;
        Ok(())
    }

    async fn set_lottery_join_command(&self, id: &str, command: &str) -> AppResult<bool> {
        let command = tagebot_core::engine::lottery::normalize_join_command(command)?;
        let res=d1_exec!(self, "UPDATE lotteries SET conditions_json=json_set(conditions_json,'$.join_command',?) WHERE id=? AND status='active' AND (?='' OR NOT EXISTS (SELECT 1 FROM lotteries other WHERE other.group_id=lotteries.group_id AND other.id<>lotteries.id AND other.status='active' AND CASE WHEN substr(trim(COALESCE(json_extract(other.conditions_json,'$.join_command'),'')),1,1)='/' THEN lower(trim(json_extract(other.conditions_json,'$.join_command'))) ELSE trim(COALESCE(json_extract(other.conditions_json,'$.join_command'),'')) END=?))", vec![Self::jv_str(&command),Self::jv_str(id),Self::jv_str(&command),Self::jv_str(&command)])?;
        Ok(res.meta().ok().flatten().and_then(|m|m.changes).unwrap_or(0)>0)
    }

    async fn add_lottery_entry(&self, e: &LotteryEntry) -> AppResult<bool> {
        let res = d1_exec!(
            self,
            "INSERT OR IGNORE INTO lottery_entries (id, lottery_id, tg_user_id, username, display_name, is_winner, prize_name, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&e.id),
                Self::jv_str(&e.lottery_id),
                Self::jv_i64(e.tg_user_id),
                Self::jv_str(&e.username),
                Self::jv_str(&e.display_name),
                Self::jv_i64(if e.is_winner { 1 } else { 0 }),
                Self::jv_str(&e.prize_name),
                Self::jv_i64(e.created_at),
            ]
        )?;
        Ok(res.meta().ok().flatten().and_then(|m| m.changes).unwrap_or(0) > 0)
    }

    async fn list_lottery_entries(&self, lottery_id: &str) -> AppResult<Vec<LotteryEntry>> {
        let rows = d1_all!(
            self,
            "SELECT * FROM lottery_entries WHERE lottery_id = ? ORDER BY created_at ASC",
            vec![Self::jv_str(lottery_id)],
            LotteryEntryRow
        )?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn mark_lottery_winners(&self,lottery_id:&str,winners:&[(i64,String)])->AppResult<()> {for(uid,prize)in winners{d1_exec!(self,"UPDATE lottery_entries SET is_winner=1,prize_name=?,redeem_code='',redeem_status='pending',redeemed_by='',redeemed_at=NULL WHERE lottery_id=? AND tg_user_id=?",vec![Self::jv_str(prize),Self::jv_str(lottery_id),Self::jv_i64(*uid)])?;}Ok(())}
    async fn list_user_winning_entries(&self,bot_id:&str,user_id:i64,limit:i64)->AppResult<Vec<LotteryEntry>> {let rows=d1_all!(self,"SELECT e.*,COALESCE(c.code,'') AS current_redeem_code,c.expires_at AS redeem_code_expires_at FROM lottery_entries e JOIN lotteries l ON l.id=e.lottery_id LEFT JOIN lottery_redeem_codes c ON c.entry_id=e.id AND c.bot_id=l.bot_id AND c.group_id=l.group_id WHERE l.bot_id=? AND e.tg_user_id=? AND e.is_winner=1 ORDER BY e.created_at DESC LIMIT ?",vec![Self::jv_str(bot_id),Self::jv_i64(user_id),Self::jv_i64(limit)],LotteryEntryRow)?;Ok(rows.into_iter().map(Into::into).collect())}
    async fn get_current_lottery_redeem_code(&self,bot_id:&str,group_id:&str,entry_id:&str,now:i64)->AppResult<Option<(String,i64)>>{#[derive(Deserialize)]struct Row{code:String,expires_at:i64}Ok(d1_first!(self,"SELECT code,expires_at FROM lottery_redeem_codes WHERE bot_id=? AND group_id=? AND entry_id=? AND expires_at>? AND redeemed_at IS NULL",vec![Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_str(entry_id),Self::jv_i64(now)],Row)?.map(|r|(r.code,r.expires_at)))}
    async fn issue_lottery_redeem_code(&self,bot_id:&str,group_id:&str,entry_id:&str,code:&str,now:i64,expires_at:i64)->AppResult<bool>{d1_exec!(self,"DELETE FROM lottery_redeem_codes WHERE bot_id=? AND group_id=? AND entry_id=? AND redeemed_at IS NULL AND expires_at<=?",vec![Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_str(entry_id),Self::jv_i64(now)])?;let r=d1_exec!(self,"INSERT OR IGNORE INTO lottery_redeem_codes(bot_id,group_id,code,entry_id,expires_at,created_at) SELECT l.bot_id,l.group_id,?,?,?,? FROM lottery_entries e JOIN lotteries l ON l.id=e.lottery_id WHERE e.id=? AND e.is_winner=1 AND e.redeem_status='pending' AND l.bot_id=? AND l.group_id=?",vec![Self::jv_str(code),Self::jv_str(entry_id),Self::jv_i64(expires_at),Self::jv_i64(now),Self::jv_str(entry_id),Self::jv_str(bot_id),Self::jv_str(group_id)])?;Ok(r.meta().map_err(d1_err)?.and_then(|m|m.changes).unwrap_or(0)==1)}
    async fn get_lottery_entry_by_redeem_code(&self,bot_id:&str,group_id:&str,code:&str)->AppResult<Option<LotteryEntry>>{Ok(d1_first!(self,"SELECT e.*,c.code AS current_redeem_code,c.expires_at AS redeem_code_expires_at FROM lottery_redeem_codes c JOIN lottery_entries e ON e.id=c.entry_id JOIN lotteries l ON l.id=e.lottery_id AND l.bot_id=c.bot_id AND l.group_id=c.group_id WHERE c.bot_id=? AND c.group_id=? AND c.code=? LIMIT 1",vec![Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_str(code)],LotteryEntryRow)?.map(Into::into))}
    async fn mark_lottery_entry_redeemed(&self,bot_id:&str,group_id:&str,entry_id:&str,code:&str,operator:&str,now:i64)->AppResult<bool>{let r=d1_exec!(self,"UPDATE lottery_entries SET redeem_status='used',redeemed_by=?,redeemed_at=? WHERE id=? AND is_winner=1 AND redeem_status='pending' AND EXISTS(SELECT 1 FROM lotteries l JOIN lottery_redeem_codes c ON c.bot_id=l.bot_id AND c.group_id=l.group_id WHERE l.id=lottery_entries.lottery_id AND l.bot_id=? AND l.group_id=? AND c.entry_id=lottery_entries.id AND c.code=? AND c.expires_at>? AND c.redeemed_at IS NULL)",vec![Self::jv_str(operator),Self::jv_i64(now),Self::jv_str(entry_id),Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_str(code),Self::jv_i64(now)])?;let changed=r.meta().map_err(d1_err)?.and_then(|m|m.changes).unwrap_or(0)==1;if changed{d1_exec!(self,"UPDATE lottery_redeem_codes SET redeemed_at=? WHERE bot_id=? AND group_id=? AND entry_id=? AND code=? AND redeemed_at IS NULL",vec![Self::jv_i64(now),Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_str(entry_id),Self::jv_str(code)])?;}Ok(changed)}
    async fn create_service_feedback_case(&self,c:&ServiceFeedbackCase)->AppResult<()>{d1_exec!(self,"INSERT OR IGNORE INTO service_feedback_cases(id,group_id,bot_id,tg_chat_id,tg_user_id,display_name,source_type,source_id,service_name,service_provider,due_at,status,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,'pending',?)",vec![Self::jv_str(&c.id),Self::jv_str(&c.group_id),Self::jv_str(&c.bot_id),Self::jv_i64(c.tg_chat_id),Self::jv_i64(c.tg_user_id),Self::jv_str(&c.display_name),Self::jv_str(&c.source_type),Self::jv_str(&c.source_id),Self::jv_str(&c.service_name),Self::jv_str(&c.service_provider),Self::jv_i64(c.due_at),Self::jv_i64(c.created_at)])?;Ok(())}
    async fn get_service_feedback_case(&self,id:&str)->AppResult<Option<ServiceFeedbackCase>>{d1_first!(self,"SELECT * FROM service_feedback_cases WHERE id=?",vec![Self::jv_str(id)],ServiceFeedbackCase)}
    async fn list_service_feedback_cases(&self,bot_id:&str,group_id:&str,user_id:Option<i64>,limit:i64)->AppResult<Vec<ServiceFeedbackCase>>{if let Some(uid)=user_id{d1_all!(self,"SELECT * FROM service_feedback_cases WHERE bot_id=? AND group_id=? AND tg_user_id=? ORDER BY due_at ASC LIMIT ?",vec![Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_i64(uid),Self::jv_i64(limit)],ServiceFeedbackCase)}else{d1_all!(self,"SELECT * FROM service_feedback_cases WHERE bot_id=? AND group_id=? ORDER BY created_at DESC LIMIT ?",vec![Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_i64(limit)],ServiceFeedbackCase)}}
    async fn list_due_service_feedback_cases(&self,now:i64,limit:i64)->AppResult<Vec<ServiceFeedbackCase>>{d1_all!(self,"SELECT * FROM service_feedback_cases WHERE status='pending' AND due_at<=? ORDER BY due_at ASC LIMIT ?",vec![Self::jv_i64(now),Self::jv_i64(limit)],ServiceFeedbackCase)}
    async fn claim_service_feedback_case(&self,id:&str,bot_id:&str,group_id:&str,now:i64)->AppResult<bool>{let r=d1_exec!(self,"UPDATE service_feedback_cases SET status='processing' WHERE id=? AND bot_id=? AND group_id=? AND status='pending' AND due_at<=?",vec![Self::jv_str(id),Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_i64(now)])?;Ok(r.meta().map_err(d1_err)?.and_then(|m|m.changes).unwrap_or(0)==1)}
    async fn mark_service_feedback_penalty_applied(&self,id:&str,bot_id:&str,group_id:&str,at:i64)->AppResult<()>{d1_exec!(self,"UPDATE service_feedback_cases SET penalty_applied_at=? WHERE id=? AND bot_id=? AND group_id=? AND status='processing' AND penalty_applied_at IS NULL",vec![Self::jv_i64(at),Self::jv_str(id),Self::jv_str(bot_id),Self::jv_str(group_id)])?;Ok(())}
    async fn release_service_feedback_case(&self,id:&str,bot_id:&str,group_id:&str)->AppResult<()>{d1_exec!(self,"UPDATE service_feedback_cases SET status='pending' WHERE id=? AND bot_id=? AND group_id=? AND status='processing'",vec![Self::jv_str(id),Self::jv_str(bot_id),Self::jv_str(group_id)])?;Ok(())}
    async fn finish_service_feedback_overdue(&self,id:&str,bot_id:&str,group_id:&str,notice:i64,penalty:Option<i64>)->AppResult<()>{d1_exec!(self,"UPDATE service_feedback_cases SET status='overdue',notice_sent_at=?,penalty_applied_at=COALESCE(?,penalty_applied_at) WHERE id=? AND bot_id=? AND group_id=? AND status='processing'",vec![Self::jv_i64(notice),Self::jv_opt_i64(penalty),Self::jv_str(id),Self::jv_str(bot_id),Self::jv_str(group_id)])?;Ok(())}
    async fn get_service_feedback_session(&self,bot_id:&str,user_id:i64)->AppResult<Option<ServiceFeedbackSession>>{d1_first!(self,"SELECT * FROM service_feedback_sessions WHERE bot_id=? AND tg_user_id=?",vec![Self::jv_str(bot_id),Self::jv_i64(user_id)],ServiceFeedbackSession)}
    async fn save_service_feedback_session(&self,s:&ServiceFeedbackSession)->AppResult<()>{d1_exec!(self,"INSERT INTO service_feedback_sessions(bot_id,group_id,tg_user_id,case_id,satisfaction_rating,service_quality_rating,staff_quality_rating,updated_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(bot_id,tg_user_id) DO UPDATE SET group_id=excluded.group_id,case_id=excluded.case_id,satisfaction_rating=excluded.satisfaction_rating,service_quality_rating=excluded.service_quality_rating,staff_quality_rating=excluded.staff_quality_rating,updated_at=excluded.updated_at",vec![Self::jv_str(&s.bot_id),Self::jv_str(&s.group_id),Self::jv_i64(s.tg_user_id),Self::jv_str(&s.case_id),Self::jv_opt_i64(s.satisfaction_rating),Self::jv_opt_i64(s.service_quality_rating),Self::jv_opt_i64(s.staff_quality_rating),Self::jv_i64(s.updated_at)])?;Ok(())}
    async fn submit_service_feedback_report(&self,r:&ServiceFeedbackReport)->AppResult<bool>{let q=d1_exec!(self,"INSERT OR IGNORE INTO service_feedback_reports(id,case_id,group_id,bot_id,tg_user_id,satisfaction_rating,service_quality_rating,staff_quality_rating,report_text,created_at) SELECT ?,c.id,c.group_id,c.bot_id,c.tg_user_id,?,?,?,?,? FROM service_feedback_cases c JOIN service_feedback_sessions s ON s.case_id=c.id AND s.bot_id=c.bot_id AND s.group_id=c.group_id AND s.tg_user_id=c.tg_user_id WHERE c.id=? AND c.tg_user_id=? AND c.bot_id=? AND c.group_id=?",vec![Self::jv_str(&r.id),Self::jv_i64(r.satisfaction_rating),Self::jv_i64(r.service_quality_rating),Self::jv_i64(r.staff_quality_rating),Self::jv_str(&r.report_text),Self::jv_i64(r.created_at),Self::jv_str(&r.case_id),Self::jv_i64(r.tg_user_id),Self::jv_str(&r.bot_id),Self::jv_str(&r.group_id)])?;let changed=q.meta().map_err(d1_err)?.and_then(|m|m.changes).unwrap_or(0)==1;if changed{d1_exec!(self,"UPDATE service_feedback_cases SET status=CASE WHEN due_at<? THEN 'submitted_late' ELSE 'submitted' END WHERE id=? AND tg_user_id=? AND bot_id=? AND group_id=? AND status IN ('pending','processing','overdue')",vec![Self::jv_i64(r.created_at),Self::jv_str(&r.case_id),Self::jv_i64(r.tg_user_id),Self::jv_str(&r.bot_id),Self::jv_str(&r.group_id)])?;d1_exec!(self,"DELETE FROM service_feedback_sessions WHERE bot_id=? AND tg_user_id=?",vec![Self::jv_str(&r.bot_id),Self::jv_i64(r.tg_user_id)])?;}Ok(changed)}
    async fn list_service_feedback_reports(&self,bot_id:&str,group_id:&str,limit:i64)->AppResult<Vec<ServiceFeedbackReport>>{d1_all!(self,"SELECT * FROM service_feedback_reports WHERE bot_id=? AND group_id=? ORDER BY created_at DESC LIMIT ?",vec![Self::jv_str(bot_id),Self::jv_str(group_id),Self::jv_i64(limit)],ServiceFeedbackReport)}

    async fn save_level_sync_job(&self, group_id: &str, after_user_id: i64, run_at: i64, error: Option<&str>) -> AppResult<()> {
        let payload = serde_json::json!({"group_id":group_id,"after_user_id":after_user_id}).to_string();
        d1_exec!(self, "INSERT INTO scheduled_jobs (id,job_type,payload_json,run_at,status,last_error,created_at) VALUES (?, 'level_tag_sync', ?, ?, 'pending', ?, ?) ON CONFLICT(id) DO UPDATE SET payload_json=excluded.payload_json,run_at=excluded.run_at,status='pending',last_error=excluded.last_error",
            vec![Self::jv_str(&format!("level-tags:{group_id}")),Self::jv_str(&payload),Self::jv_i64(run_at),Self::jv_opt_str(&error.map(str::to_owned)),Self::jv_i64(chrono::Utc::now().timestamp())])?;
        Ok(())
    }
    async fn level_sync_member_ids(&self, group_id: &str, after_user_id: i64, limit: i64) -> AppResult<Vec<i64>> {
        #[derive(serde::Deserialize)] struct MemberId { tg_user_id: i64 }
        let rows = d1_all!(self, "SELECT tg_user_id FROM group_members WHERE group_id=? AND tg_user_id>? ORDER BY tg_user_id LIMIT ?",
            vec![Self::jv_str(group_id),Self::jv_i64(after_user_id),Self::jv_i64(limit)], MemberId)?;
        Ok(rows.into_iter().map(|m|m.tg_user_id).collect())
    }

    async fn enqueue_job(&self, j: &ScheduledJob) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO scheduled_jobs (id, job_type, payload_json, run_at, status, last_error, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&j.id),
                Self::jv_str(&j.job_type),
                Self::jv_str(&j.payload_json),
                Self::jv_i64(j.run_at),
                Self::jv_str(&j.status),
                Self::jv_opt_str(&j.last_error),
                Self::jv_i64(j.created_at),
            ]
        )?;
        Ok(())
    }

    async fn claim_anonymous_admin_command(&self,id:&str,now:i64)->AppResult<bool> {
        let result=d1_exec!(self,"INSERT INTO scheduled_jobs (id,job_type,payload_json,run_at,status,created_at) VALUES (?, 'anonymous_admin_claim', '{}', ?, 'done', ?) ON CONFLICT(id) DO NOTHING",vec![Self::jv_str(id),Self::jv_i64(now),Self::jv_i64(now)])?;
        Ok(result.meta().map_err(d1_err)?.and_then(|m|m.changes).unwrap_or(0)==1)
    }

    async fn due_level_sync_jobs(&self, now: i64) -> AppResult<Vec<ScheduledJob>> {
        d1_all!(
            self,
            "SELECT * FROM scheduled_jobs WHERE status = 'pending' AND job_type = 'level_tag_sync' AND run_at <= ? ORDER BY run_at ASC LIMIT ?",
            vec![Self::jv_i64(now), Self::jv_i64(1)],
            ScheduledJob
        )
    }

    async fn list_due_jobs(&self, now: i64, limit: i64) -> AppResult<Vec<ScheduledJob>> {
        d1_all!(
            self,
            "SELECT * FROM scheduled_jobs WHERE status = 'pending' AND job_type <> 'level_tag_sync' AND run_at <= ? ORDER BY run_at ASC LIMIT ?",
            vec![Self::jv_i64(now), Self::jv_i64(limit)],
            ScheduledJob
        )
    }

    async fn mark_job_done(&self, id: &str) -> AppResult<()> {
        d1_exec!(self, "UPDATE scheduled_jobs SET status = 'done' WHERE id = ?", vec![Self::jv_str(id)])?;
        Ok(())
    }

    async fn retry_job(&self, id: &str, run_at: i64, err: &str) -> AppResult<()> {
        d1_exec!(self, "UPDATE scheduled_jobs SET run_at=?, last_error=? WHERE id=? AND status='pending'", vec![Self::jv_i64(run_at), Self::jv_str(err), Self::jv_str(id)])?;
        Ok(())
    }

    async fn mark_job_failed(&self, id: &str, err: &str) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE scheduled_jobs SET status = 'failed', last_error = ? WHERE id = ?",
            vec![Self::jv_str(err), Self::jv_str(id)]
        )?;
        Ok(())
    }

    async fn create_broadcast(&self, b: &BroadcastTask) -> AppResult<()> {
        let gids = serde_json::to_string(&b.target_group_ids).unwrap_or_else(|_| "[]".into());
        d1_exec!(
            self,
            "INSERT INTO broadcast_tasks (id, bot_id, created_by, content, parse_mode, target_group_ids_json, topic_id, status, sent_count, failed_count, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&b.id),
                Self::jv_str(&b.bot_id),
                Self::jv_str(&b.created_by),
                Self::jv_str(&b.content),
                Self::jv_str(&b.parse_mode),
                Self::jv_str(&gids),
                Self::jv_opt_i64(b.topic_id),
                Self::jv_str(&b.status),
                Self::jv_i64(b.sent_count),
                Self::jv_i64(b.failed_count),
                Self::jv_i64(b.created_at),
            ]
        )?;
        Ok(())
    }

    async fn list_broadcasts(&self, owner_user_id: Option<&str>, limit: i64) -> AppResult<Vec<BroadcastTask>> {
        let rows = if let Some(owner) = owner_user_id {
            d1_all!(self, isolation_queries::BROADCASTS_BY_OWNER, vec![Self::jv_str(owner), Self::jv_i64(limit)], BroadcastRow)?
        } else {
            d1_all!(self, isolation_queries::BROADCASTS_ALL, vec![Self::jv_i64(limit)], BroadcastRow)?
        };
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn update_broadcast(&self, b: &BroadcastTask) -> AppResult<()> {
        d1_exec!(
            self,
            "UPDATE broadcast_tasks SET status=?, sent_count=?, failed_count=? WHERE id=?",
            vec![
                Self::jv_str(&b.status),
                Self::jv_i64(b.sent_count),
                Self::jv_i64(b.failed_count),
                Self::jv_str(&b.id),
            ]
        )?;
        Ok(())
    }

    async fn add_audit_log(&self, l: &AuditLog) -> AppResult<()> {
        d1_exec!(
            self,
            "INSERT INTO audit_logs (id, user_id, username, action, target_type, target_id, detail, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Self::jv_str(&l.id),
                Self::jv_opt_str(&l.user_id),
                Self::jv_str(&l.username),
                Self::jv_str(&l.action),
                Self::jv_str(&l.target_type),
                Self::jv_str(&l.target_id),
                Self::jv_str(&l.detail),
                Self::jv_i64(l.created_at),
            ]
        )?;
        Ok(())
    }

    async fn list_audit_logs(&self, limit: i64) -> AppResult<Vec<AuditLog>> {
        d1_all!(
            self,
            "SELECT * FROM audit_logs ORDER BY created_at DESC LIMIT ?",
            vec![Self::jv_i64(limit)],
            AuditLog
        )
    }

    async fn get_dashboard_stats(&self, owner_user_id: Option<&str>) -> AppResult<DashboardStats> {
        let stats = if let Some(owner) = owner_user_id {
            d1_first!(self, isolation_queries::DASHBOARD_BY_OWNER, vec![Self::jv_str(owner)], DashboardStats)?
        } else {
            d1_first!(self, isolation_queries::DASHBOARD_ALL, vec![], DashboardStats)?
        };
        stats.ok_or_else(|| AppError::Storage("dashboard query returned no result".into()))
    }
}
