CREATE TABLE IF NOT EXISTS level_permission_whitelist (
    group_id TEXT NOT NULL,
    tg_user_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (group_id, tg_user_id)
);
