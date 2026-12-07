// Keep tenant-scoped SQL in one place so it can be exercised against the
// shared SQLite/D1 schema by the native storage contract tests.
pub const BROADCASTS_BY_OWNER: &str = "SELECT t.* FROM broadcast_tasks t JOIN bots b ON t.bot_id=b.id WHERE CASE WHEN json_valid(t.target_group_ids_json) THEN CASE WHEN json_type(t.target_group_ids_json)='array' THEN json_array_length(t.target_group_ids_json)>0 AND NOT EXISTS (SELECT 1 FROM json_each(t.target_group_ids_json) j WHERE NOT EXISTS (SELECT 1 FROM group_access_grants ga JOIN groups g ON g.id=ga.group_id WHERE ga.user_id=? AND ga.group_id=j.value AND g.bot_id=t.bot_id AND COALESCE(json_extract(g.settings_json,'$.removed_from_management'),0)=0)) ELSE 0 END ELSE 0 END ORDER BY t.created_at DESC LIMIT ?";
pub const BROADCASTS_ALL: &str = "SELECT * FROM broadcast_tasks ORDER BY created_at DESC LIMIT ?";
pub const GROUPS_BY_BOT_AND_OWNER: &str = "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE g.bot_id = ? AND EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=g.id AND ga.user_id = ?) ORDER BY g.updated_at DESC";
pub const GROUPS_BY_BOT: &str = "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE g.bot_id = ? ORDER BY g.updated_at DESC";
pub const GROUPS_ALL: &str = "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id ORDER BY g.updated_at DESC";
pub const LOTTERIES_BY_GROUP_AND_OWNER: &str = "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l INNER JOIN groups g ON l.group_id = g.id AND l.bot_id = g.bot_id INNER JOIN bots b ON g.bot_id = b.id WHERE l.group_id = ? AND EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=l.group_id AND ga.user_id = ?) ORDER BY l.created_at DESC";

pub const DASHBOARD_BY_OWNER: &str = r#"WITH accessible_groups AS (SELECT g.id,g.bot_id FROM groups g JOIN bots b ON b.id=g.bot_id JOIN group_access_grants ga ON ga.group_id=g.id WHERE ga.user_id=?1 AND COALESCE(json_extract(g.settings_json,'$.removed_from_management'),0)=0) SELECT (SELECT COUNT(DISTINCT bot_id) FROM accessible_groups) AS total_bots,(SELECT COUNT(DISTINCT a.bot_id) FROM accessible_groups a JOIN bots b ON b.id=a.bot_id WHERE b.is_active=1) AS active_bots,(SELECT COUNT(*) FROM accessible_groups) AS total_groups,(SELECT COUNT(*) FROM group_members m JOIN accessible_groups a ON a.id=m.group_id) AS total_members,(SELECT COALESCE(SUM(m.points),0) FROM group_members m JOIN accessible_groups a ON a.id=m.group_id) AS total_points_issued,(SELECT COUNT(*) FROM lotteries l JOIN accessible_groups a ON a.id=l.group_id AND a.bot_id=l.bot_id WHERE l.status='active') AS active_lotteries,(SELECT COUNT(*) FROM pending_verifications v JOIN accessible_groups a ON a.id=v.group_id AND a.bot_id=v.bot_id WHERE v.status='pending') AS pending_verifications,0 AS total_users"#;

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
