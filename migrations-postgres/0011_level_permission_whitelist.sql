CREATE TABLE IF NOT EXISTS level_permission_whitelist (
    group_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY (group_id, tg_user_id)
);
