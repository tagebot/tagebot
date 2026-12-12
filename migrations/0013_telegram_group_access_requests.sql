CREATE TABLE IF NOT EXISTS telegram_group_access_requests (
    group_id TEXT NOT NULL,
    tg_chat_id INTEGER NOT NULL,
    telegram_id INTEGER NOT NULL,
    telegram_username TEXT NOT NULL DEFAULT '',
    display_name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    requested_at INTEGER NOT NULL,
    reviewed_by TEXT,
    reviewed_at INTEGER,
    PRIMARY KEY (group_id, telegram_id)
);
CREATE INDEX IF NOT EXISTS idx_telegram_group_access_request_status
    ON telegram_group_access_requests(status, requested_at);
