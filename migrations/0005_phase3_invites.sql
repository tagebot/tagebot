-- TeleOps Phase 3 PRD: Native Telegram Invite Links & Join Request Tracking

CREATE TABLE IF NOT EXISTS invite_links (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    creator_tg_id INTEGER NOT NULL,
    creator_name TEXT NOT NULL DEFAULT '',
    invite_url TEXT NOT NULL,
    name TEXT NOT NULL DEFAULT '',
    creates_join_request INTEGER NOT NULL DEFAULT 0,
    uses_count INTEGER NOT NULL DEFAULT 0,
    is_revoked INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    UNIQUE(group_id, invite_url)
);

CREATE INDEX IF NOT EXISTS idx_invite_links_group ON invite_links(group_id, uses_count DESC);
CREATE INDEX IF NOT EXISTS idx_invite_links_creator ON invite_links(group_id, creator_tg_id);
