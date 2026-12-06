// Keep tenant-scoped SQL in one place so it can be exercised against the
// shared SQLite/D1 schema by the native storage contract tests.
pub const BROADCASTS_BY_OWNER: &str = "SELECT t.* FROM broadcast_tasks t INNER JOIN bots b ON t.bot_id = b.id WHERE b.owner_user_id = ? ORDER BY t.created_at DESC LIMIT ?";
pub const BROADCASTS_ALL: &str = "SELECT * FROM broadcast_tasks ORDER BY created_at DESC LIMIT ?";
pub const GROUPS_BY_BOT_AND_OWNER: &str = "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE g.bot_id = ? AND b.owner_user_id = ? ORDER BY g.updated_at DESC";
pub const GROUPS_BY_BOT: &str = "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE g.bot_id = ? ORDER BY g.updated_at DESC";
pub const GROUPS_ALL: &str = "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id ORDER BY g.updated_at DESC";
pub const LOTTERIES_BY_GROUP_AND_OWNER: &str = "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l INNER JOIN groups g ON l.group_id = g.id AND l.bot_id = g.bot_id INNER JOIN bots b ON g.bot_id = b.id WHERE l.group_id = ? AND b.owner_user_id = ? ORDER BY l.created_at DESC";

pub const DASHBOARD_BY_OWNER: &str = r#"
    SELECT
      (SELECT COUNT(*) FROM bots WHERE owner_user_id = ?1) AS total_bots,
      (SELECT COUNT(*) FROM bots WHERE owner_user_id = ?1 AND is_active = 1) AS active_bots,
      (SELECT COUNT(*) FROM groups g JOIN bots b ON g.bot_id = b.id WHERE b.owner_user_id = ?1) AS total_groups,
      (SELECT COUNT(*) FROM group_members m JOIN groups g ON m.group_id = g.id JOIN bots b ON g.bot_id = b.id WHERE b.owner_user_id = ?1) AS total_members,
      (SELECT COALESCE(SUM(m.points), 0) FROM group_members m JOIN groups g ON m.group_id = g.id JOIN bots b ON g.bot_id = b.id WHERE b.owner_user_id = ?1) AS total_points_issued,
      (SELECT COUNT(*) FROM lotteries l JOIN bots b ON l.bot_id = b.id WHERE b.owner_user_id = ?1 AND l.status = 'active') AS active_lotteries,
      (SELECT COUNT(*) FROM pending_verifications v JOIN bots b ON v.bot_id = b.id WHERE b.owner_user_id = ?1 AND v.status = 'pending') AS pending_verifications,
      1 AS total_users
"#;

pub const DASHBOARD_ALL: &str = r#"
    SELECT
      (SELECT COUNT(*) FROM bots) AS total_bots,
      (SELECT COUNT(*) FROM bots WHERE is_active = 1) AS active_bots,
      (SELECT COUNT(*) FROM groups g JOIN bots b ON g.bot_id = b.id) AS total_groups,
      (SELECT COUNT(*) FROM group_members m JOIN groups g ON m.group_id = g.id JOIN bots b ON g.bot_id = b.id) AS total_members,
      (SELECT COALESCE(SUM(m.points), 0) FROM group_members m JOIN groups g ON m.group_id = g.id JOIN bots b ON g.bot_id = b.id) AS total_points_issued,
      (SELECT COUNT(*) FROM lotteries l JOIN bots b ON l.bot_id = b.id WHERE l.status = 'active') AS active_lotteries,
      (SELECT COUNT(*) FROM pending_verifications v JOIN bots b ON v.bot_id = b.id WHERE v.status = 'pending') AS pending_verifications,
      (SELECT COUNT(*) FROM users) AS total_users
"#;
