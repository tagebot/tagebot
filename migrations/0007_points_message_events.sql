-- One event per observed message, including messages that earned no points.
-- This keeps retries from awarding an already processed message after a
-- cooldown or daily cap has changed.
CREATE TABLE IF NOT EXISTS points_message_events (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    tg_user_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
