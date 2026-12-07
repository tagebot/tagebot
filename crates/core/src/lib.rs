pub mod api;
pub mod crypto;
pub mod engine;
pub mod error;
pub mod models;
pub mod state;
pub mod telegram;
pub mod traits;

pub const INIT_SQL: &str = include_str!("../../../migrations/0001_init.sql");
pub const ENHANCEMENTS_SQL: &str = include_str!("../../../migrations/0002_enhancements.sql");
pub const PHASE1_SQL: &str = include_str!("../../../migrations/0003_phase1_pipeline.sql");
pub const PHASE2_SQL: &str = include_str!("../../../migrations/0004_phase2_engagement.sql");
pub const PHASE3_SQL: &str = include_str!("../../../migrations/0005_phase3_invites.sql");
pub const MALL_ACCOUNTING_SQL: &str = include_str!("../../../migrations/0006_mall_accounting.sql");
pub const POINTS_MESSAGE_EVENTS_SQL: &str = include_str!("../../../migrations/0007_points_message_events.sql");
pub const POINTS_TRANSFERS_SQL: &str = include_str!("../../../migrations/0008_points_transfers.sql");
pub const CUSTOM_MEMBER_TAGS_SQL: &str = include_str!("../../../migrations/0009_custom_user_member_tags.sql");
pub const GROUP_ACCESS_GRANTS_SQL: &str = include_str!("../../../migrations/0010_group_access_grants.sql");
