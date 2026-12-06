-- TeleOps Unified Database Schema (PostgreSQL)

-- 1. Users & RBAC
CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'tenant_admin', -- super_admin | tenant_admin | group_mod
    totp_secret TEXT,
    totp_enabled BIGINT NOT NULL DEFAULT 0,
    telegram_id BIGINT,
    is_active BIGINT NOT NULL DEFAULT 1,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS user_group_roles (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'group_mod',
    created_at BIGINT NOT NULL,
    UNIQUE(user_id, group_id)
);

-- 2. Multi-Bot Management
CREATE TABLE IF NOT EXISTS bots (
    id TEXT PRIMARY KEY,
    owner_user_id TEXT NOT NULL,
    name TEXT NOT NULL,
    username TEXT NOT NULL DEFAULT '',
    tg_bot_id BIGINT NOT NULL DEFAULT 0,
    token_encrypted TEXT NOT NULL,
    webhook_secret TEXT NOT NULL,
    webhook_url TEXT NOT NULL DEFAULT '',
    mode TEXT NOT NULL DEFAULT 'webhook', -- webhook | polling
    is_active BIGINT NOT NULL DEFAULT 1,
    last_error TEXT,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);

-- 3. Groups & Settings
CREATE TABLE IF NOT EXISTS groups (
    id TEXT PRIMARY KEY, -- internal UUID
    bot_id TEXT NOT NULL,
    tg_chat_id BIGINT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    chat_type TEXT NOT NULL DEFAULT 'supergroup', -- group | supergroup | channel
    is_forum BIGINT NOT NULL DEFAULT 0,
    is_active BIGINT NOT NULL DEFAULT 1,
    settings_json TEXT NOT NULL DEFAULT '{}',
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    UNIQUE(bot_id, tg_chat_id)
);

-- 4. Group Members
CREATE TABLE IF NOT EXISTS group_members (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    username TEXT NOT NULL DEFAULT '',
    first_name TEXT NOT NULL DEFAULT '',
    last_name TEXT NOT NULL DEFAULT '',
    points BIGINT NOT NULL DEFAULT 0,
    total_checkins BIGINT NOT NULL DEFAULT 0,
    checkin_streak BIGINT NOT NULL DEFAULT 0,
    last_checkin_date TEXT NOT NULL DEFAULT '', -- YYYY-MM-DD in group timezone
    warns_count BIGINT NOT NULL DEFAULT 0,
    is_whitelisted BIGINT NOT NULL DEFAULT 0,
    is_banned BIGINT NOT NULL DEFAULT 0,
    is_muted BIGINT NOT NULL DEFAULT 0,
    message_count BIGINT NOT NULL DEFAULT 0,
    last_points_msg_at BIGINT NOT NULL DEFAULT 0,
    daily_msg_points BIGINT NOT NULL DEFAULT 0,
    daily_msg_points_date TEXT NOT NULL DEFAULT '',
    invited_by_tg_id BIGINT,
    joined_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    UNIQUE(group_id, tg_user_id)
);

-- 5. Pending Join Verifications
CREATE TABLE IF NOT EXISTS pending_verifications (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    tg_chat_id BIGINT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    verify_msg_id BIGINT NOT NULL DEFAULT 0,
    challenge_type TEXT NOT NULL DEFAULT 'math', -- button | math | emoji
    expected_answer TEXT NOT NULL,
    attempts BIGINT NOT NULL DEFAULT 0,
    max_attempts BIGINT NOT NULL DEFAULT 3,
    expires_at BIGINT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending', -- pending | passed | failed | expired
    created_at BIGINT NOT NULL
);

-- 6. Moderation: Filter Rules & Warns
CREATE TABLE IF NOT EXISTS filter_rules (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    name TEXT NOT NULL,
    pattern TEXT NOT NULL,
    is_regex BIGINT NOT NULL DEFAULT 0,
    action TEXT NOT NULL DEFAULT 'delete', -- delete | warn | mute | kick | ban
    mute_seconds BIGINT NOT NULL DEFAULT 3600,
    reply_text TEXT NOT NULL DEFAULT '',
    is_active BIGINT NOT NULL DEFAULT 1,
    created_at BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS member_warns (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    operator_name TEXT NOT NULL DEFAULT '',
    created_at BIGINT NOT NULL
);

-- 7. Points Ledger & Referrals
CREATE TABLE IF NOT EXISTS points_ledger (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    delta BIGINT NOT NULL,
    balance_after BIGINT NOT NULL,
    source TEXT NOT NULL, -- checkin | message | referral | lottery_cost | lottery_refund | admin_adjust | keyword
    remark TEXT NOT NULL DEFAULT '',
    created_at BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS referral_logs (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    referrer_tg_id BIGINT NOT NULL,
    invitee_tg_id BIGINT NOT NULL,
    reward_points BIGINT NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'pending', -- pending | rewarded
    created_at BIGINT NOT NULL,
    UNIQUE(group_id, invitee_tg_id)
);

-- 8. Lotteries / Giveaways
CREATE TABLE IF NOT EXISTS lotteries (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    tg_chat_id BIGINT NOT NULL,
    tg_message_id BIGINT NOT NULL DEFAULT 0,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    prize TEXT NOT NULL,
    winner_count BIGINT NOT NULL DEFAULT 1,
    cost_points BIGINT NOT NULL DEFAULT 0,
    min_points BIGINT NOT NULL DEFAULT 0,
    draw_type TEXT NOT NULL DEFAULT 'time', -- time | count | manual
    draw_at BIGINT,
    max_participants BIGINT,
    conditions_json TEXT NOT NULL DEFAULT '{}',
    status TEXT NOT NULL DEFAULT 'active', -- active | drawn | cancelled
    created_by TEXT NOT NULL DEFAULT '',
    created_at BIGINT NOT NULL,
    drawn_at BIGINT
);

CREATE TABLE IF NOT EXISTS lottery_entries (
    id TEXT PRIMARY KEY,
    lottery_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    username TEXT NOT NULL DEFAULT '',
    display_name TEXT NOT NULL DEFAULT '',
    is_winner BIGINT NOT NULL DEFAULT 0,
    prize_name TEXT NOT NULL DEFAULT '',
    redeem_code TEXT NOT NULL DEFAULT '',
    redeem_status TEXT NOT NULL DEFAULT '',
    redeemed_by TEXT NOT NULL DEFAULT '',
    redeemed_at BIGINT,
    created_at BIGINT NOT NULL,
    UNIQUE(lottery_id, tg_user_id)
);

-- 9. Scheduled Jobs (Unified for Docker Tokio & Cloudflare Cron Triggers)
CREATE TABLE IF NOT EXISTS scheduled_jobs (
    id TEXT PRIMARY KEY,
    job_type TEXT NOT NULL, -- verify_timeout | lottery_draw | delete_message | broadcast
    payload_json TEXT NOT NULL,
    run_at BIGINT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending', -- pending | done | failed
    last_error TEXT,
    created_at BIGINT NOT NULL
);

-- 10. Broadcasts & Audit Logs
CREATE TABLE IF NOT EXISTS broadcast_tasks (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    created_by TEXT NOT NULL,
    content TEXT NOT NULL,
    parse_mode TEXT NOT NULL DEFAULT 'HTML',
    target_group_ids_json TEXT NOT NULL DEFAULT '[]',
    topic_id BIGINT,
    status TEXT NOT NULL DEFAULT 'pending', -- pending | sent | partial | failed
    sent_count BIGINT NOT NULL DEFAULT 0,
    failed_count BIGINT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY,
    user_id TEXT,
    username TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL,
    target_type TEXT NOT NULL DEFAULT '',
    target_id TEXT NOT NULL DEFAULT '',
    detail TEXT NOT NULL DEFAULT '',
    created_at BIGINT NOT NULL
);

-- Indexes for query performance
CREATE INDEX IF NOT EXISTS idx_bots_owner ON bots(owner_user_id);
CREATE INDEX IF NOT EXISTS idx_groups_bot ON groups(bot_id);
CREATE INDEX IF NOT EXISTS idx_members_group_points ON group_members(group_id, points DESC);
CREATE INDEX IF NOT EXISTS idx_ledger_group_user ON points_ledger(group_id, tg_user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_pending_verify_lookup ON pending_verifications(group_id, tg_user_id, status);
CREATE INDEX IF NOT EXISTS idx_lotteries_group_status ON lotteries(group_id, status);
CREATE INDEX IF NOT EXISTS idx_jobs_due ON scheduled_jobs(status, run_at);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_logs(created_at DESC);
