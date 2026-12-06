-- TeleOps Phase 2 Enhancements: Global Settings, Points Mall & Redemption, Multi-Prize Conditional Lotteries

-- 1. Global System Settings (Super Admin Only)
CREATE TABLE IF NOT EXISTS system_settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at BIGINT NOT NULL
);

-- 2. Points Mall & Redemption Codes (EchoWaveBot feature)
CREATE TABLE IF NOT EXISTS mall_items (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    cost_points BIGINT NOT NULL DEFAULT 100,
    stock BIGINT NOT NULL DEFAULT -1, -- -1 means unlimited
    is_active BIGINT NOT NULL DEFAULT 1,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS mall_redemptions (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL,
    item_title TEXT NOT NULL DEFAULT '',
    group_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    display_name TEXT NOT NULL DEFAULT '',
    cost_points BIGINT NOT NULL DEFAULT 0,
    redeem_code TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL DEFAULT 'pending', -- pending | used | cancelled
    used_by TEXT NOT NULL DEFAULT '',
    used_at BIGINT,
    created_at BIGINT NOT NULL
);

-- 3. Multi-Prize Lotteries
CREATE TABLE IF NOT EXISTS lottery_prizes (
    id TEXT PRIMARY KEY,
    lottery_id TEXT NOT NULL,
    name TEXT NOT NULL,
    quantity BIGINT NOT NULL DEFAULT 1,
    sort_order BIGINT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL
);

-- 4. Daily Check-in & Makeup Records (for Check-in Calendar & Makeup)
CREATE TABLE IF NOT EXISTS checkin_records (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    checkin_date TEXT NOT NULL, -- YYYY-MM-DD
    is_makeup BIGINT NOT NULL DEFAULT 0,
    points_earned BIGINT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL,
    UNIQUE(group_id, tg_user_id, checkin_date)
);

-- Indexes
CREATE INDEX IF NOT EXISTS idx_mall_items_group ON mall_items(group_id, is_active);
CREATE INDEX IF NOT EXISTS idx_mall_redemptions_group ON mall_redemptions(group_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_mall_redemptions_code ON mall_redemptions(redeem_code);
CREATE INDEX IF NOT EXISTS idx_lottery_prizes_lottery ON lottery_prizes(lottery_id, sort_order ASC);
CREATE INDEX IF NOT EXISTS idx_checkin_records_lookup ON checkin_records(group_id, tg_user_id, checkin_date);
