-- Durable request IDs make operator retries safe even if the old account later
-- receives new points. Both ledger rows and this result commit atomically.
CREATE TABLE IF NOT EXISTS points_transfers (
    request_id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    old_tg_user_id INTEGER NOT NULL,
    new_tg_user_id INTEGER NOT NULL,
    fee_percent INTEGER NOT NULL CHECK(fee_percent BETWEEN 0 AND 100),
    operator_id TEXT NOT NULL,
    operator_name TEXT NOT NULL,
    source_points INTEGER NOT NULL,
    fee_points INTEGER NOT NULL,
    transferred INTEGER NOT NULL,
    new_balance INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_points_transfers_group_created
    ON points_transfers(group_id, created_at DESC);
