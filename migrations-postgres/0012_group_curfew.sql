CREATE TABLE IF NOT EXISTS group_curfew_state (
    tg_chat_id BIGINT PRIMARY KEY,
    group_id TEXT NOT NULL,
    bot_id TEXT NOT NULL,
    phase TEXT NOT NULL DEFAULT 'off',
    original_json TEXT NOT NULL DEFAULT '',
    applied_json TEXT NOT NULL DEFAULT '',
    override_value BIGINT,
    override_until BIGINT,
    lease_token TEXT NOT NULL DEFAULT '',
    lease_until BIGINT NOT NULL DEFAULT 0,
    last_error TEXT NOT NULL DEFAULT ''
);
