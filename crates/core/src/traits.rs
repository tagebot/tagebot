use crate::error::{AppError, AppResult};
use crate::models::*;
use async_trait::async_trait;

#[async_trait]
pub trait HttpClient: Send + Sync {
    async fn post_json(&self, url: &str, body: &serde_json::Value) -> AppResult<serde_json::Value>;
    async fn get_json(&self, url: &str) -> AppResult<serde_json::Value>;
    /// AI providers use a separate authenticated transport with outbound-network protections.
    async fn post_ai_json(&self, _url: &str, _key: &str, _body: &serde_json::Value) -> AppResult<serde_json::Value> {
        Err(AppError::BadRequest("当前运行环境尚不支持安全的 AI 接口连接".into()))
    }
}

#[async_trait]
pub trait StorageRepo: Send + Sync {
    async fn get_curfew_state(&self, tg_chat_id: i64) -> AppResult<Option<CurfewState>>;
    async fn claim_curfew(&self, group_id: &str, bot_id: &str, tg_chat_id: i64, token: &str, now: i64) -> AppResult<bool>;
    async fn save_curfew_state(&self, state: &CurfewState) -> AppResult<()>;
    async fn release_curfew(&self, tg_chat_id: i64, token: &str) -> AppResult<()>;
    async fn has_level_permission_whitelist(&self, group_id: &str, tg_user_id: i64) -> AppResult<bool>;
    async fn set_level_permission_whitelist(&self, group_id: &str, tg_user_id: i64, enabled: bool, now: i64) -> AppResult<()>;
    // --- Global System Settings (Super Admin) ---
    async fn get_system_settings(&self) -> AppResult<SystemSettings>;
    async fn save_system_settings(&self, settings: &SystemSettings) -> AppResult<()>;
    async fn get_login_ip_security(&self, ip_address: &str) -> AppResult<Option<LoginIpSecurityState>>;
    async fn record_login_ip_failure(&self, ip_address: &str, now: i64, window_seconds: i64, max_failures: i64, ban_seconds: i64) -> AppResult<LoginIpSecurityState>;
    async fn clear_login_ip_failures(&self, ip_address: &str, now: i64) -> AppResult<()>;
    async fn list_login_ip_security(&self, limit: i64) -> AppResult<Vec<LoginIpSecurityState>>;
    async fn set_login_ip_block(&self, ip_address: &str, blocked: bool, reason: &str, now: i64) -> AppResult<()>;
    async fn create_login_captcha(&self, challenge: &LoginCaptchaChallenge) -> AppResult<()>;
    async fn get_active_login_captcha(&self, ip_address: &str, now: i64) -> AppResult<Option<LoginCaptchaChallenge>>;
    async fn consume_login_captcha(&self, id: &str, ip_address: &str, answer_hash: &str, now: i64) -> AppResult<bool>;
    async fn create_telegram_login_ticket(&self, ticket: &TelegramLoginTicket) -> AppResult<()>;
    async fn get_telegram_login_ticket(&self, token_hash: &str, now: i64) -> AppResult<Option<TelegramLoginTicket>>;
    async fn consume_telegram_login_ticket(&self, token_hash: &str, now: i64) -> AppResult<Option<TelegramLoginTicket>>;

    // --- Users ---
    async fn count_users(&self) -> AppResult<i64>;
    async fn create_user(&self, user: &User) -> AppResult<()>;
    async fn get_user_by_id(&self, id: &str) -> AppResult<Option<User>>;
    async fn get_user_by_username(&self, username: &str) -> AppResult<Option<User>>;
    async fn get_user_by_telegram_id(&self, telegram_id: i64) -> AppResult<Option<User>>;
    async fn list_users(&self) -> AppResult<Vec<User>>;
    /// Update only if the caller's version is current, preventing stale account writes.
    async fn update_user(&self, user: &User, expected_updated_at: i64) -> AppResult<()>;
    async fn delete_user(&self, id: &str) -> AppResult<()>;

    // Explicit group grants; ownership of a Bot is not a group grant.
    async fn list_group_access_grants(&self, user_id: &str) -> AppResult<Vec<GroupAccessGrant>>;
    async fn grant_group_access(&self, grant: &GroupAccessGrant) -> AppResult<()>;
    async fn revoke_group_access(&self, user_id: &str, group_id: &str) -> AppResult<()>;
    /// Apply a grant change and its audit record atomically.
    async fn set_group_access_audited(&self, grant: &GroupAccessGrant, enabled: bool, audit: &AuditLog) -> AppResult<()>;

    // Telegram group-owner login requests. Approval and the matching exact-group
    // grant are committed together to prevent cross-group access or review races.
    async fn list_telegram_group_access_requests(&self) -> AppResult<Vec<TelegramGroupAccessRequest>>;
    async fn upsert_telegram_group_access_request(&self, request: &TelegramGroupAccessRequest) -> AppResult<()>;
    async fn review_telegram_group_access_request(
        &self,
        group_id: &str,
        telegram_id: i64,
        approved: bool,
        reviewer_id: &str,
        reviewed_at: i64,
        grant: Option<&GroupAccessGrant>,
        audit: &AuditLog,
    ) -> AppResult<bool>;

    // --- Bots ---
    async fn create_bot(&self, bot: &BotRecord) -> AppResult<()>;
    async fn get_bot(&self, id: &str) -> AppResult<Option<BotRecord>>;
    async fn list_bots(&self, owner_user_id: Option<&str>) -> AppResult<Vec<BotRecord>>;
    async fn update_bot(&self, bot: &BotRecord) -> AppResult<()>;
    /// Update only Telegram identity if the credential and previously observed
    /// ID still match; leave concurrent reception configuration untouched.
    async fn set_bot_identity_if_unchanged(&self, id: &str, token_encrypted: &str, expected_tg_bot_id: i64, tg_bot_id: i64, username: &str, now: i64) -> AppResult<bool>;
    async fn delete_bot(&self, id: &str) -> AppResult<()>;

    // --- Groups ---
    async fn upsert_group(&self, group: &GroupRecord) -> AppResult<GroupRecord>;
    /// Move one bot's existing group identity to Telegram's new supergroup ID.
    /// Returns false if the old identity is not known. Never merges a different
    /// existing group, since it may own unrelated settings or accounting data.
    async fn migrate_group_chat(&self, bot_id: &str, old_chat_id: i64, new_chat_id: i64, now: i64) -> AppResult<bool>;
    async fn get_group(&self, id: &str) -> AppResult<Option<GroupRecord>>;
    async fn get_group_by_chat(&self, bot_id: &str, tg_chat_id: i64) -> AppResult<Option<GroupRecord>>;
    /// Set the bot's current Telegram membership without changing group settings.
    async fn set_group_membership(&self, bot_id: &str, tg_chat_id: i64, active: bool) -> AppResult<()>;
    async fn list_groups(&self, bot_id: Option<&str>, owner_user_id: Option<&str>) -> AppResult<Vec<GroupRecord>>;
    async fn list_bot_groups_page(&self, bot_id: &str, offset: i64, limit: i64) -> AppResult<Vec<GroupRecord>>;
    /// Hide a channel or inactive group, or explicitly restore one, preserving history.
    async fn set_group_removed(&self, bot_id: &str, group_id: &str, removed: bool) -> AppResult<bool>;
    async fn update_group_settings(&self, group_id: &str, settings: &GroupSettings) -> AppResult<()>;
    /// Update a single allowlisted boolean without overwriting unrelated settings.
    /// Returns false if the group is no longer attached to this bot.
    async fn set_group_bool_setting(&self, bot_id: &str, group_id: &str, key: &str, enabled: bool) -> AppResult<bool>;

    // --- Group Members ---
    async fn upsert_member(&self, member: &GroupMember) -> AppResult<GroupMember>;
    async fn get_member(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<GroupMember>>;
    async fn list_members(&self, group_id: &str, search: Option<&str>, limit: i64, offset: i64) -> AppResult<Vec<GroupMember>>;
    async fn top_members(&self, group_id: &str, limit: i64) -> AppResult<Vec<GroupMember>>;
    async fn top_checkin_streak_members(&self, group_id: &str, limit: i64, offset: i64) -> AppResult<(Vec<GroupMember>, i64)>;
    async fn update_member(&self, member: &GroupMember) -> AppResult<()>;
    /// Update only the member's custom tag IDs, leaving points and moderation state untouched.
    async fn set_member_custom_tag_ids(&self, group_id: &str, tg_user_id: i64, tag_ids: &[String]) -> AppResult<()>;

    // --- Check-in Calendar & Makeup Records ---
    async fn add_checkin_record(&self, rec: &CheckinRecord) -> AppResult<bool>;
    async fn list_checkin_records_by_prefix(&self, group_id: &str, tg_user_id: i64, ym_prefix: &str) -> AppResult<Vec<CheckinRecord>>;
    async fn list_recent_checkin_dates(&self, group_id: &str, tg_user_id: i64, limit: i64) -> AppResult<Vec<String>>;

    // --- Verifications ---
    async fn create_verification(&self, v: &PendingVerification) -> AppResult<()>;
    async fn get_pending_verification(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<PendingVerification>>;
    async fn get_verification_by_id(&self, id: &str) -> AppResult<Option<PendingVerification>>;
    async fn update_verification(&self, v: &PendingVerification) -> AppResult<()>;

    // --- Filter Rules & Warns ---
    async fn create_filter_rule(&self, rule: &FilterRule) -> AppResult<()>;
    async fn list_filter_rules(&self, group_id: &str) -> AppResult<Vec<FilterRule>>;
    async fn delete_filter_rule(&self, id: &str) -> AppResult<()>;
    async fn add_warn_record(&self, group_id: &str, tg_user_id: i64, reason: &str, operator: &str, now: i64) -> AppResult<()>;

    // --- Phase 1 PRD: Auto-Reply Rules & Report Logs ---
    async fn create_auto_reply(&self, rule: &AutoReplyRule) -> AppResult<()>;
    async fn list_auto_replies(&self, group_id: &str) -> AppResult<Vec<AutoReplyRule>>;
    async fn update_auto_reply(&self, rule: &AutoReplyRule) -> AppResult<()>;
    async fn delete_auto_reply(&self, id: &str) -> AppResult<()>;
    async fn add_report_log(&self, log: &ReportLog) -> AppResult<i64>; // returns total unique reporters for this target_msg_id

    // --- Points & Referrals ---
    async fn transfer_points_atomic(&self, _group_id: &str, _old_id: i64, _new_id: i64, _fee_percent: i64, _operator_id: &str, _operator: &str, _request_id: &str, _now: i64) -> AppResult<(i64, i64)> {
        Err(AppError::Internal("积分继承暂不支持当前存储后端".into()))
    }
    /// Atomically apply one points adjustment and insert its ledger entry.
    /// The caller supplies a stable entry id; retries with the same id and the
    /// same operation return its original balance without applying it twice.
    /// Reject insufficient balances and integer overflow; never partially write.
    /// `entry.balance_after` is ignored and computed by the storage backend.
    async fn atomic_adjust_points(&self, entry: &PointsLedger) -> AppResult<i64>;
    /// Debit one group message exactly once. A recorded insufficient balance
    /// returns None on every replay, even if the member is later credited.
    /// Successful replays return the member's current balance without a debit.
    async fn atomic_charge_message(&self, _entry: &PointsLedger) -> AppResult<Option<i64>> {
        Err(AppError::Internal("发言扣分事务暂不支持当前存储后端".into()))
    }
    /// Persist the unique daily check-in, counters, points and ledger in one
    /// transaction. `rec.points_earned` is the base award; `None` means the
    /// date was already recorded and has not been awarded again.
    async fn atomic_award_checkin(
        &self, rec: &CheckinRecord, today: &str, yesterday: &str,
        streak_bonus: i64, max_streak_bonus: i64,
    ) -> AppResult<Option<(GroupMember, i64)>>;
    /// Record the message id even when no points are granted; update message
    /// count, cooldown/daily cap, balance and ledger atomically. Replayed ids
    /// must never grant points or increment counts twice.
    async fn atomic_award_message_points(
        &self, entry: &PointsLedger, local_day: &str, cooldown_secs: i64, daily_cap: i64,
    ) -> AppResult<GroupMember>;
    async fn add_points_ledger(&self, entry: &PointsLedger) -> AppResult<()>;
    async fn list_points_ledger(&self, group_id: &str, tg_user_id: Option<i64>, limit: i64) -> AppResult<Vec<PointsLedgerRecord>>;
    async fn upsert_referral(&self, r: &ReferralLog) -> AppResult<()>;
    async fn get_pending_referral(&self, group_id: &str, invitee_tg_id: i64) -> AppResult<Option<ReferralLog>>;
    async fn mark_referral_rewarded(&self, id: &str, reward_points: i64) -> AppResult<()>;

    // --- Points Mall & Redemptions ---
    /// Reserve stock, debit points, insert the ledger and create the order as
    /// one transaction. Replaying the same request returns the same order.
    async fn redeem_mall_atomic(&self, _bot_id: &str, _request_key: &str, _item_id: &str, _tg_user_id: i64, _display_name: &str, _now: i64) -> AppResult<MallRedeemOutcome> {
        Err(AppError::Internal("商城事务暂不支持当前存储后端".into()))
    }
    async fn mark_mall_redemption_used_atomic(&self, _id: &str, _operator: &str, _now: i64) -> AppResult<bool> {
        Err(AppError::Internal("商城核销暂不支持当前存储后端".into()))
    }
    async fn list_user_redemptions(&self, _bot_id: &str, _user_id: i64, _limit: i64) -> AppResult<Vec<MallRedemption>> {
        Err(AppError::Internal("商城订单查询暂不支持当前存储后端".into()))
    }
    async fn mark_mall_delivery(&self, _request_key: &str, _delivered: bool, _now: i64) -> AppResult<()> {
        Err(AppError::Internal("商城投递状态暂不支持当前存储后端".into()))
    }
    async fn mark_user_redemptions_delivered(&self, _bot_id: &str, _user_id: i64, _redemption_ids: &[String], _now: i64) -> AppResult<()> {
        Err(AppError::Internal("商城投递状态暂不支持当前存储后端".into()))
    }
    async fn create_mall_item(&self, item: &MallItem) -> AppResult<()>;
    async fn get_mall_item(&self, id: &str) -> AppResult<Option<MallItem>>;
    async fn list_mall_items(&self, group_id: &str, active_only: bool) -> AppResult<Vec<MallItem>>;
    /// Compare the complete editable snapshot so a checkout cannot have its
    /// stock decrement overwritten by a stale administrator edit.
    async fn update_mall_item(&self, item: &MallItem, expected: &MallItem) -> AppResult<()>;
    async fn delete_mall_item(&self, id: &str) -> AppResult<()>;
    async fn create_redemption(&self, r: &MallRedemption) -> AppResult<()>;
    async fn get_redemption_by_code(&self, code: &str) -> AppResult<Option<MallRedemption>>;
    async fn list_redemptions(&self, group_id: &str, limit: i64) -> AppResult<Vec<MallRedemption>>;
    async fn mark_redemption_used(&self, id: &str, used_by: &str, used_at: i64) -> AppResult<()>;

    // --- Phase 2: Virtual CDKey Pool (M4-08) ---
    async fn add_mall_cdkeys(&self, keys: &[MallCdKey]) -> AppResult<usize>;
    async fn claim_available_cdkey(&self, item_id: &str, tg_user_id: i64, now: i64) -> AppResult<Option<MallCdKey>>;
    async fn count_available_cdkeys(&self, item_id: &str) -> AppResult<i64>;

    // --- Phase 2: Red Packets (M4-05) ---
    async fn create_packet_accounted(&self, _packet: &RedPacket) -> AppResult<bool> {
        Err(AppError::Internal("红包事务暂不支持当前存储后端".into()))
    }
    async fn claim_packet_accounted(&self, _packet_id: &str, _claim: &RedPacketClaim) -> AppResult<Option<(RedPacket, i64, i64)>> {
        Err(AppError::Internal("红包事务暂不支持当前存储后端".into()))
    }
    async fn expire_packet_accounted(&self, _packet_id: &str, _now: i64) -> AppResult<Option<(RedPacket, i64)>> {
        Err(AppError::Internal("红包事务暂不支持当前存储后端".into()))
    }
    async fn cancel_unpublished_packet(&self, _packet_id: &str, _now: i64) -> AppResult<Option<(RedPacket, i64)>> {
        Err(AppError::Internal("红包事务暂不支持当前存储后端".into()))
    }
    async fn set_packet_message_id(&self, _packet_id: &str, _message_id: i64) -> AppResult<()> {
        Err(AppError::Internal("红包事务暂不支持当前存储后端".into()))
    }
    async fn create_red_packet(&self, p: &RedPacket) -> AppResult<()>;
    async fn get_red_packet(&self, id: &str) -> AppResult<Option<RedPacket>>;
    async fn list_red_packets(&self, group_id: &str, limit: i64) -> AppResult<Vec<RedPacket>>;
    async fn update_red_packet(&self, p: &RedPacket) -> AppResult<()>;
    async fn claim_red_packet_atomic(&self, packet_id: &str, claim: &RedPacketClaim) -> AppResult<Option<RedPacket>>;
    async fn list_red_packet_claims(&self, packet_id: &str) -> AppResult<Vec<RedPacketClaim>>;

    // --- Phase 2: Speech Streaks (M2-08) ---
    async fn get_user_streak(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<UserStreak>>;
    async fn upsert_user_streak(&self, streak: &UserStreak) -> AppResult<()>;

    // --- Phase 3: Native Invite Links (M6) ---
    async fn create_invite_link(&self, rec: &InviteLinkRecord) -> AppResult<()>;
    async fn get_user_invite_link(&self, group_id: &str, creator_tg_id: i64) -> AppResult<Option<InviteLinkRecord>>;
    async fn get_invite_link_by_url(&self, group_id: &str, invite_url: &str) -> AppResult<Option<InviteLinkRecord>>;
    async fn increment_invite_link_uses(&self, id: &str) -> AppResult<()>;
    async fn list_invite_links(&self, group_id: &str, limit: i64) -> AppResult<Vec<InviteLinkRecord>>;

    // --- Lotteries & Multi-Prizes ---
    async fn create_lottery(&self, lottery: &Lottery) -> AppResult<()>;
    async fn get_lottery(&self, id: &str) -> AppResult<Option<Lottery>>;
    async fn list_lotteries(&self, group_id: Option<&str>, owner_user_id: Option<&str>) -> AppResult<Vec<Lottery>>;
    async fn update_lottery(&self, lottery: &Lottery) -> AppResult<()>;
    /// Delete a completed/cancelled lottery and its entries, prizes and pending draw job.
    /// Financial ledger rows and member balances must remain untouched.
    async fn delete_lottery_if_inactive(&self, id: &str) -> AppResult<bool>;
    async fn add_lottery_prize(&self, prize: &LotteryPrize) -> AppResult<()>;
    async fn list_lottery_prizes(&self, lottery_id: &str) -> AppResult<Vec<LotteryPrize>>;
    async fn delete_lottery_prize(&self, prize_id: &str) -> AppResult<()>;
    async fn add_lottery_entry(&self, entry: &LotteryEntry) -> AppResult<bool>;
    /// Validate active/deadline/capacity and atomically insert enrollment and its debit.
    /// False means already enrolled; unsupported backends fail before any mutation.
    async fn atomic_join_lottery(&self, _entry: &LotteryEntry, _min_points: i64) -> AppResult<bool> {
        Err(AppError::BadRequest("当前存储后端暂不支持安全抽奖报名事务".into()))
    }
    async fn set_lottery_join_command(&self, id: &str, command: &str) -> AppResult<bool>;

    async fn list_lottery_entries(&self, lottery_id: &str) -> AppResult<Vec<LotteryEntry>>;
    async fn mark_lottery_winners(&self, lottery_id: &str, winners: &[(i64, String)]) -> AppResult<()>;
    async fn list_user_winning_entries(&self, bot_id: &str, tg_user_id: i64, limit: i64) -> AppResult<Vec<LotteryEntry>>;
    async fn get_current_lottery_redeem_code(&self, bot_id: &str, group_id: &str, entry_id: &str, now: i64) -> AppResult<Option<(String, i64)>>;
    async fn issue_lottery_redeem_code(&self, bot_id: &str, group_id: &str, entry_id: &str, code: &str, now: i64, expires_at: i64) -> AppResult<bool>;
    async fn get_lottery_entry_by_redeem_code(&self, bot_id: &str, group_id: &str, code: &str) -> AppResult<Option<LotteryEntry>>;
    async fn mark_lottery_entry_redeemed(&self, bot_id: &str, group_id: &str, entry_id: &str, code: &str, redeemed_by: &str, redeemed_at: i64) -> AppResult<bool>;

    async fn create_service_feedback_case(&self, case: &ServiceFeedbackCase) -> AppResult<()>;
    async fn get_service_feedback_case(&self, case_id: &str) -> AppResult<Option<ServiceFeedbackCase>>;
    async fn list_service_feedback_cases(&self, bot_id: &str, group_id: &str, tg_user_id: Option<i64>, limit: i64) -> AppResult<Vec<ServiceFeedbackCase>>;
    async fn list_due_service_feedback_cases(&self, now: i64, limit: i64) -> AppResult<Vec<ServiceFeedbackCase>>;
    async fn claim_service_feedback_case(&self, case_id: &str, bot_id: &str, group_id: &str, now: i64) -> AppResult<bool>;
    async fn mark_service_feedback_penalty_applied(&self, case_id: &str, bot_id: &str, group_id: &str, applied_at: i64) -> AppResult<()>;
    async fn release_service_feedback_case(&self, case_id: &str, bot_id: &str, group_id: &str) -> AppResult<()>;
    async fn finish_service_feedback_overdue(&self, case_id: &str, bot_id: &str, group_id: &str, notice_sent_at: i64, penalty_applied_at: Option<i64>) -> AppResult<()>;
    async fn get_service_feedback_session(&self, bot_id: &str, tg_user_id: i64) -> AppResult<Option<ServiceFeedbackSession>>;
    async fn save_service_feedback_session(&self, session: &ServiceFeedbackSession) -> AppResult<()>;
    async fn submit_service_feedback_report(&self, report: &ServiceFeedbackReport) -> AppResult<bool>;
    async fn list_service_feedback_reports(&self, bot_id: &str, group_id: &str, limit: i64) -> AppResult<Vec<ServiceFeedbackReport>>;

    // --- Scheduled Jobs ---
    async fn due_level_sync_jobs(&self, now: i64) -> AppResult<Vec<ScheduledJob>>;
    async fn enqueue_job(&self, job: &ScheduledJob) -> AppResult<()>;
    /// Reserve an anonymous administrator update before executing a non-idempotent action.
    async fn claim_anonymous_admin_command(&self, _id:&str, _now:i64)->AppResult<bool> {
        Err(AppError::BadRequest("当前数据库不支持安全的匿名管理命令".into()))
    }
    /// One durable reconciliation cursor per group; never creates parallel chains.
    async fn save_level_sync_job(&self, group_id: &str, after_user_id: i64, run_at: i64, error: Option<&str>) -> AppResult<()>;
    async fn level_sync_member_ids(&self, group_id: &str, after_user_id: i64, limit: i64) -> AppResult<Vec<i64>>;
    async fn list_due_jobs(&self, now: i64, limit: i64) -> AppResult<Vec<ScheduledJob>>;
    async fn mark_job_done(&self, id: &str) -> AppResult<()>;
    async fn mark_job_failed(&self, id: &str, err: &str) -> AppResult<()>;
    async fn retry_job(&self, id: &str, run_at: i64, err: &str) -> AppResult<()>;

    // --- Broadcasts & Audit ---
    async fn create_broadcast(&self, b: &BroadcastTask) -> AppResult<()>;
    async fn list_broadcasts(&self, owner_user_id: Option<&str>, limit: i64) -> AppResult<Vec<BroadcastTask>>;
    async fn update_broadcast(&self, b: &BroadcastTask) -> AppResult<()>;
    async fn add_audit_log(&self, log: &AuditLog) -> AppResult<()>;
    async fn list_audit_logs(&self, limit: i64) -> AppResult<Vec<AuditLog>>;

    // --- Stats ---
    async fn get_dashboard_stats(&self, owner_user_id: Option<&str>) -> AppResult<DashboardStats>;
}
