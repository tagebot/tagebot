CREATE TABLE IF NOT EXISTS lottery_redeem_codes (
    bot_id TEXT NOT NULL, group_id TEXT NOT NULL, code TEXT NOT NULL CHECK(length(code) = 4),
    entry_id TEXT NOT NULL, expires_at BIGINT NOT NULL, created_at BIGINT NOT NULL,
    redeemed_at BIGINT, PRIMARY KEY(bot_id, code),
    UNIQUE(bot_id, group_id, entry_id)
);
CREATE INDEX IF NOT EXISTS idx_lottery_redeem_codes_entry ON lottery_redeem_codes(bot_id, group_id, entry_id);
