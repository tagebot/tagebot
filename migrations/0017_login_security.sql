CREATE TABLE IF NOT EXISTS login_ip_security (
    ip_address TEXT PRIMARY KEY,
    failure_count INTEGER NOT NULL DEFAULT 0,
    window_started_at INTEGER NOT NULL DEFAULT 0,
    blocked_until INTEGER NOT NULL DEFAULT 0,
    manual_block INTEGER NOT NULL DEFAULT 0,
    reason TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_login_ip_security_recent ON login_ip_security(updated_at DESC);

CREATE TABLE IF NOT EXISTS login_captcha_challenges (
    id TEXT PRIMARY KEY,
    ip_address TEXT NOT NULL,
    answer_hash TEXT NOT NULL,
    question TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    consumed_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_login_captcha_expiry ON login_captcha_challenges(expires_at);

CREATE TABLE IF NOT EXISTS telegram_login_tickets (
    token_hash TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    telegram_id INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    consumed_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_telegram_login_ticket_expiry ON telegram_login_tickets(expires_at);
