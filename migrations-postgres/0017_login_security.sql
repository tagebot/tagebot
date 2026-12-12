CREATE TABLE login_ip_security (
    ip_address TEXT PRIMARY KEY,
    failure_count BIGINT NOT NULL DEFAULT 0,
    window_started_at BIGINT NOT NULL DEFAULT 0,
    blocked_until BIGINT NOT NULL DEFAULT 0,
    manual_block BIGINT NOT NULL DEFAULT 0,
    reason TEXT NOT NULL DEFAULT '',
    updated_at BIGINT NOT NULL
);
CREATE INDEX idx_login_ip_security_recent ON login_ip_security(updated_at DESC);

CREATE TABLE login_captcha_challenges (
    id TEXT PRIMARY KEY,
    ip_address TEXT NOT NULL,
    answer_hash TEXT NOT NULL,
    question TEXT NOT NULL,
    expires_at BIGINT NOT NULL,
    consumed_at BIGINT
);
CREATE INDEX idx_login_captcha_expiry ON login_captcha_challenges(expires_at);

CREATE TABLE telegram_login_tickets (
    token_hash TEXT PRIMARY KEY,
    bot_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    telegram_id BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    consumed_at BIGINT
);
CREATE INDEX idx_telegram_login_ticket_expiry ON telegram_login_tickets(expires_at);
