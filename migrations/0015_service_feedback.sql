CREATE TABLE IF NOT EXISTS service_feedback_cases (
    id TEXT PRIMARY KEY, group_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    tg_chat_id INTEGER NOT NULL, tg_user_id INTEGER NOT NULL,
    display_name TEXT NOT NULL DEFAULT '', source_type TEXT NOT NULL, source_id TEXT NOT NULL,
    service_name TEXT NOT NULL DEFAULT '', service_provider TEXT NOT NULL DEFAULT '',
    due_at INTEGER NOT NULL, status TEXT NOT NULL DEFAULT 'pending',
    notice_sent_at INTEGER, penalty_applied_at INTEGER, created_at INTEGER NOT NULL,
    UNIQUE(bot_id, source_type, source_id)
);
CREATE INDEX IF NOT EXISTS idx_service_feedback_due ON service_feedback_cases(status, due_at);
CREATE INDEX IF NOT EXISTS idx_service_feedback_user ON service_feedback_cases(bot_id, group_id, tg_user_id, status, due_at);
CREATE TABLE IF NOT EXISTS service_feedback_reports (
    id TEXT PRIMARY KEY, case_id TEXT NOT NULL UNIQUE, group_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    tg_user_id INTEGER NOT NULL, satisfaction_rating INTEGER NOT NULL,
    service_quality_rating INTEGER NOT NULL, staff_quality_rating INTEGER NOT NULL,
    report_text TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_service_feedback_reports_group ON service_feedback_reports(bot_id, group_id, created_at DESC);
CREATE TABLE IF NOT EXISTS service_feedback_sessions (
    bot_id TEXT NOT NULL, tg_user_id INTEGER NOT NULL, case_id TEXT NOT NULL,
    satisfaction_rating INTEGER, service_quality_rating INTEGER, staff_quality_rating INTEGER,
    updated_at INTEGER NOT NULL, PRIMARY KEY(bot_id, tg_user_id)
);
