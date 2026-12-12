ALTER TABLE service_feedback_sessions ADD COLUMN group_id TEXT NOT NULL DEFAULT '';
UPDATE service_feedback_sessions
SET group_id = COALESCE((SELECT group_id FROM service_feedback_cases WHERE id = service_feedback_sessions.case_id), '')
WHERE group_id = '';
CREATE INDEX IF NOT EXISTS idx_service_feedback_session_group
ON service_feedback_sessions(bot_id, group_id, tg_user_id);

DROP INDEX IF EXISTS idx_service_feedback_due;
DROP INDEX IF EXISTS idx_service_feedback_user;
ALTER TABLE service_feedback_cases RENAME TO service_feedback_cases_legacy;
CREATE TABLE service_feedback_cases (
    id TEXT PRIMARY KEY, group_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    tg_chat_id INTEGER NOT NULL, tg_user_id INTEGER NOT NULL,
    display_name TEXT NOT NULL DEFAULT '', source_type TEXT NOT NULL, source_id TEXT NOT NULL,
    service_name TEXT NOT NULL DEFAULT '', service_provider TEXT NOT NULL DEFAULT '',
    due_at INTEGER NOT NULL, status TEXT NOT NULL DEFAULT 'pending',
    notice_sent_at INTEGER, penalty_applied_at INTEGER, created_at INTEGER NOT NULL,
    UNIQUE(bot_id, group_id, source_type, source_id)
);
INSERT INTO service_feedback_cases SELECT * FROM service_feedback_cases_legacy;
DROP TABLE service_feedback_cases_legacy;
CREATE INDEX idx_service_feedback_due ON service_feedback_cases(status, due_at);
CREATE INDEX idx_service_feedback_user ON service_feedback_cases(bot_id, group_id, tg_user_id, status, due_at);
