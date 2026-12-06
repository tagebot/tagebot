-- TeleOps Phase 1 PRD: Auto-Reply Rules & Report Logs (SQLite & Cloudflare D1 Compatible)

CREATE TABLE IF NOT EXISTS auto_reply_rules (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    keyword TEXT NOT NULL,
    match_type TEXT NOT NULL DEFAULT 'contains', -- exact | contains | prefix | regex
    reply_text TEXT NOT NULL,
    delete_trigger INTEGER NOT NULL DEFAULT 0,
    delete_after_secs INTEGER NOT NULL DEFAULT 0,
    cooldown_secs INTEGER NOT NULL DEFAULT 10,
    priority INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS report_logs (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    tg_chat_id INTEGER NOT NULL,
    target_msg_id INTEGER NOT NULL,
    target_user_id INTEGER NOT NULL,
    reporter_user_id INTEGER NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open', -- open | resolved | ignored
    created_at INTEGER NOT NULL,
    UNIQUE(group_id, target_msg_id, reporter_user_id)
);

CREATE INDEX IF NOT EXISTS idx_auto_reply_group ON auto_reply_rules(group_id, is_active, priority DESC);
CREATE INDEX IF NOT EXISTS idx_report_logs_group ON report_logs(group_id, target_msg_id);
