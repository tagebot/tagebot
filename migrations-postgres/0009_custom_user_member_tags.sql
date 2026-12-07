ALTER TABLE group_members ADD COLUMN IF NOT EXISTS custom_tag_ids_json TEXT NOT NULL DEFAULT '[]';
