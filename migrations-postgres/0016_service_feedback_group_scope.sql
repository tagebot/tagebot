ALTER TABLE service_feedback_sessions ADD COLUMN IF NOT EXISTS group_id TEXT NOT NULL DEFAULT '';
UPDATE service_feedback_sessions s
SET group_id = COALESCE((SELECT c.group_id FROM service_feedback_cases c WHERE c.id = s.case_id), '')
WHERE group_id = '';
CREATE INDEX IF NOT EXISTS idx_service_feedback_session_group
ON service_feedback_sessions(bot_id, group_id, tg_user_id);

ALTER TABLE service_feedback_cases
    DROP CONSTRAINT IF EXISTS service_feedback_cases_bot_id_source_type_source_id_key;
CREATE UNIQUE INDEX IF NOT EXISTS idx_service_feedback_group_source
ON service_feedback_cases(bot_id, group_id, source_type, source_id);
