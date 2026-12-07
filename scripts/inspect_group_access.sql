-- Read-only preflight for either SQLite or PostgreSQL before migration 0010.
-- Rows in the first query must be reviewed before the unique index is created.
SELECT tg_bot_id, COUNT(*) AS duplicate_records
FROM bots WHERE tg_bot_id > 0 GROUP BY tg_bot_id HAVING COUNT(*) > 1;

-- Inventory former Bot owners and each distinct Bot/group record. No grants
-- are changed by this report; use the administrator UI to review assignments.
SELECT b.owner_user_id, b.id AS bot_id, b.name AS bot_name, b.username AS bot_username,
       g.id AS group_id, g.title AS group_title, g.tg_chat_id, g.is_active
FROM bots b JOIN groups g ON g.bot_id = b.id
ORDER BY b.owner_user_id, b.id, g.id;

-- The same Telegram group can have multiple Bot-specific records. Each keeps
-- independent configuration, members, points and activities.
SELECT tg_chat_id, COUNT(*) AS bot_group_records
FROM groups GROUP BY tg_chat_id HAVING COUNT(*) > 1;
