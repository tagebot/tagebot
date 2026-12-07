CREATE TABLE IF NOT EXISTS group_access_grants (
    group_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    granted_by TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY (group_id, user_id)
);
CREATE INDEX IF NOT EXISTS idx_group_access_user ON group_access_grants(user_id, group_id);
-- Legacy collisions must be reviewed before enabling the unique constraint.
CREATE UNIQUE INDEX IF NOT EXISTS idx_bots_unique_telegram_id ON bots(tg_bot_id) WHERE tg_bot_id > 0;
