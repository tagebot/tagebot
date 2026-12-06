-- TeleOps Phase 2 PRD: Red Packets, Virtual CDKey Pool, Speech Streaks & Random Drops

CREATE TABLE IF NOT EXISTS red_packets (
    id TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    tg_chat_id INTEGER NOT NULL,
    tg_message_id INTEGER NOT NULL DEFAULT 0,
    creator_tg_id INTEGER NOT NULL,
    creator_name TEXT NOT NULL DEFAULT '',
    packet_type TEXT NOT NULL DEFAULT 'lucky', -- lucky | equal | password
    password TEXT NOT NULL DEFAULT '',
    total_points INTEGER NOT NULL,
    remaining_points INTEGER NOT NULL,
    total_count INTEGER NOT NULL,
    remaining_count INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'active', -- active | finished | expired
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS red_packet_claims (
    id TEXT PRIMARY KEY,
    packet_id TEXT NOT NULL,
    tg_user_id INTEGER NOT NULL,
    display_name TEXT NOT NULL DEFAULT '',
    amount INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(packet_id, tg_user_id)
);

CREATE TABLE IF NOT EXISTS mall_cdkeys (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    code TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'available', -- available | claimed
    claimed_by_tg_id INTEGER,
    claimed_at INTEGER,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS user_streaks (
    group_id TEXT NOT NULL,
    tg_user_id INTEGER NOT NULL,
    current_streak INTEGER NOT NULL DEFAULT 0,
    max_streak INTEGER NOT NULL DEFAULT 0,
    last_active_date TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(group_id, tg_user_id)
);

CREATE INDEX IF NOT EXISTS idx_red_packets_group ON red_packets(group_id, status);
CREATE INDEX IF NOT EXISTS idx_cdkeys_item_status ON mall_cdkeys(item_id, status);
