-- A callback identifies one completed redemption, including delivery state.
-- Telegram sends happen after commit, so a failed send never loses the code.
CREATE TABLE IF NOT EXISTS mall_redemption_requests (
    request_key TEXT PRIMARY KEY,
    item_id TEXT NOT NULL,
    tg_user_id INTEGER NOT NULL,
    redemption_id TEXT NOT NULL UNIQUE,
    balance_after INTEGER NOT NULL,
    is_cdkey INTEGER NOT NULL CHECK (is_cdkey IN (0, 1)),
    delivery_status TEXT NOT NULL DEFAULT 'pending',
    delivery_error TEXT NOT NULL DEFAULT '',
    delivery_updated_at INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_mall_redemption_requests_delivery
    ON mall_redemption_requests(delivery_status, created_at);
