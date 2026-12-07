CREATE TABLE IF NOT EXISTS group_curfew_state (
    tg_chat_id INTEGER PRIMARY KEY,
    group_id TEXT NOT NULL,
    bot_id TEXT NOT NULL,
    phase TEXT NOT NULL DEFAULT 'off',
    original_json TEXT NOT NULL DEFAULT '',
    applied_json TEXT NOT NULL DEFAULT '',
    override_value INTEGER,
    override_until INTEGER,
    lease_token TEXT NOT NULL DEFAULT '',
    lease_until INTEGER NOT NULL DEFAULT 0,
    last_error TEXT NOT NULL DEFAULT ''
);
