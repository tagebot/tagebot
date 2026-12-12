CREATE TABLE IF NOT EXISTS service_feedback_cases (
    id TEXT PRIMARY KEY, group_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    tg_chat_id BIGINT NOT NULL, tg_user_id BIGINT NOT NULL,
    display_name TEXT NOT NULL DEFAULT '', source_type TEXT NOT NULL, source_id TEXT NOT NULL,
    service_name TEXT NOT NULL DEFAULT '', service_provider TEXT NOT NULL DEFAULT '',
    due_at BIGINT NOT NULL, status TEXT NOT NULL DEFAULT 'pending',
    notice_sent_at BIGINT, penalty_applied_at BIGINT, created_at BIGINT NOT NULL,
    UNIQUE(bot_id, source_type, source_id)
);
CREATE INDEX IF NOT EXISTS idx_service_feedback_due ON service_feedback_cases(status, due_at);
CREATE INDEX IF NOT EXISTS idx_service_feedback_user ON service_feedback_cases(bot_id, group_id, tg_user_id, status, due_at);
CREATE TABLE IF NOT EXISTS service_feedback_reports (
    id TEXT PRIMARY KEY, case_id TEXT NOT NULL UNIQUE, group_id TEXT NOT NULL, bot_id TEXT NOT NULL,
    tg_user_id BIGINT NOT NULL, satisfaction_rating BIGINT NOT NULL,
    service_quality_rating BIGINT NOT NULL, staff_quality_rating BIGINT NOT NULL,
    report_text TEXT NOT NULL DEFAULT '', created_at BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_service_feedback_reports_group ON service_feedback_reports(bot_id, group_id, created_at DESC);
CREATE TABLE IF NOT EXISTS service_feedback_sessions (
    bot_id TEXT NOT NULL, tg_user_id BIGINT NOT NULL, case_id TEXT NOT NULL,
    satisfaction_rating BIGINT, service_quality_rating BIGINT, staff_quality_rating BIGINT,
    updated_at BIGINT NOT NULL, PRIMARY KEY(bot_id, tg_user_id)
);
