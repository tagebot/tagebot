pub mod auth;
pub mod login_security;
pub mod bots;
pub mod bot_group_sync;
pub mod groups;
pub mod lotteries;
pub mod mall;
pub mod members;
pub mod middleware;
pub mod users;
pub mod webhook;
pub mod service_feedback;

use crate::state::AppState;
use axum::{
    routing::{delete, get, post, put},
    Json, Router,
};
use serde_json::json;

/// The image embeds its CI build version; local builds use the first version.
pub fn application_version() -> &'static str {
    option_env!("TAGEBOT_BUILD_VERSION")
        .or(option_env!("TELEOPS_BUILD_VERSION"))
        .unwrap_or("0.1.1")
}

pub fn build_api_router(state: AppState) -> Router {
    Router::new()
        // Health check
        .route(
            "/api/health",
            get(|| async {
                Json(json!({
                    "ok": true,
                    "service": "tagebot",
                    "version": application_version()
                }))
            }),
        )
        // Telegram Webhook
        .route("/api/webhook/:bot_id", post(webhook::telegram_webhook))
        // Auth
        .route("/api/auth/setup-status", get(auth::setup_status))
        .route("/api/auth/security", get(login_security::security_status))
        .route("/api/auth/setup", post(auth::setup_admin))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/telegram/config", get(auth::telegram_login_config))
        .route("/api/auth/telegram", post(auth::telegram_login))
        .route("/api/auth/telegram/ticket-login", post(auth::telegram_ticket_login))
        .route("/api/auth/telegram/link", post(auth::link_telegram))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/2fa/setup", post(auth::setup_2fa))
        .route("/api/auth/2fa/enable", post(auth::enable_2fa))
        .route("/api/auth/2fa/disable", post(auth::disable_2fa))
        .route("/api/auth/change-password", post(auth::change_password))
        // Dashboard
        .route("/api/dashboard/stats", get(users::dashboard_stats))
        // Multi-Bot Management
        .route("/api/bots", get(bots::list_bots).post(bots::create_bot))
        .route(
            "/api/bots/:id",
            put(bots::update_bot).delete(bots::delete_bot),
        )
        .route("/api/bots/:id/webhook", post(bots::set_webhook))
        .route("/api/bots/:id/reception-status", get(bots::reception_status))
        .route("/api/bots/:id/sync-profile", post(bots::sync_profile))
        .route("/api/bots/:id/sync-commands", post(bots::sync_commands))
        .route("/api/bots/:id/sync-group", post(bot_group_sync::sync_group))
        .route("/api/admin/group-settings-copy", post(groups::copy_group_settings))
        // Groups, Filters & Broadcasts
        .route("/api/groups", get(groups::list_groups))
        .route("/api/groups/:id", get(groups::get_group).delete(groups::remove_group))
        .route(
            "/api/groups/:id/settings",
            put(groups::update_group_settings),
        )
        .route("/api/groups/:id/commands", get(groups::get_group_commands).put(groups::update_group_commands))
        .route("/api/groups/:id/commands/sync", post(groups::sync_group_commands))
        .route("/api/groups/:id/channel", get(groups::get_channel).delete(groups::remove_group))
        .route("/api/groups/:id/channel/title", put(groups::update_channel_title))
        .route("/api/groups/:id/channel/description", put(groups::update_channel_description))
        .route("/api/groups/:id/force-sub/check", post(groups::check_force_sub_target))
        .route("/api/groups/:id/curfew", get(groups::get_curfew).post(groups::set_curfew))
        .route("/api/groups/:id/ai", get(groups::get_ai_settings).put(groups::set_ai_settings))
        .route("/api/groups/:id/ai/test", post(groups::test_ai_settings))
        .route("/api/groups/:id/service-feedback", get(service_feedback::get_settings).put(service_feedback::put_settings))
        .route("/api/groups/:id/service-feedback/reports", get(service_feedback::list_reports))
        .route(
            "/api/groups/:id/filters",
            get(groups::list_filters).post(groups::create_filter),
        )
        .route(
            "/api/groups/:id/filters/:rule_id",
            delete(groups::delete_filter),
        )
        .route(
            "/api/groups/:id/auto-replies",
            get(groups::list_auto_replies).post(groups::create_auto_reply),
        )
        .route(
            "/api/groups/:id/auto-replies/:rule_id",
            put(groups::update_auto_reply).delete(groups::delete_auto_reply),
        )
        .route("/api/groups/:id/invites", get(groups::list_invites))
        .route("/api/groups/:id/red-packets", get(groups::list_red_packets))
        .route(
            "/api/broadcasts",
            get(groups::list_broadcasts).post(groups::create_broadcast),
        )
        // Members & Points
        .route("/api/groups/:id/members", get(members::list_members))
        .route("/api/groups/:id/members/:tg_user_id/custom-tags", put(members::set_member_custom_tags))
        .route("/api/groups/:id/members/:tg_user_id/level-tag", post(members::sync_level_tag))
        .route(
            "/api/groups/:id/members/inherit",
            post(members::inherit_points_api),
        )
        .route(
            "/api/groups/:id/members/:tg_user_id/points",
            post(members::adjust_member_points),
        )
        .route(
            "/api/groups/:id/members/:tg_user_id/action",
            post(members::member_action),
        )
        .route("/api/groups/:id/ledger", get(members::list_ledger))
        // Lotteries & Multi-Prizes
        .route(
            "/api/lotteries",
            get(lotteries::list_lotteries).post(lotteries::create_lottery),
        )
        .route("/api/lotteries/preview", post(lotteries::preview_lottery))
        .route("/api/lotteries/:id", delete(lotteries::delete_lottery_record))
        .route(
            "/api/lotteries/:id/prizes",
            post(lotteries::add_prize),
        )
        .route(
            "/api/lotteries/:id/prizes/:prize_id",
            delete(lotteries::delete_prize),
        )
        .route(
            "/api/lotteries/:id/entries",
            get(lotteries::list_lottery_entries),
        )
        .route("/api/lotteries/:id/join-command", put(lotteries::update_join_command))
        .route("/api/lotteries/:id/publish", post(lotteries::republish_lottery))
        .route("/api/lotteries/:id/draw", post(lotteries::trigger_draw))
        .route("/api/lotteries/:id/cancel", post(lotteries::trigger_cancel))
        // Points Mall & Redemption Codes (EchoWaveBot)
        .route(
            "/api/groups/:id/mall/items",
            get(mall::list_mall_items).post(mall::create_mall_item),
        )
        .route(
            "/api/groups/:id/mall/items/:item_id",
            put(mall::update_mall_item).delete(mall::delete_mall_item),
        )
        .route(
            "/api/groups/:id/mall/items/:item_id/cdkeys",
            post(mall::import_cdkeys),
        )
        .route(
            "/api/groups/:id/mall/redemptions",
            get(mall::list_redemptions),
        )
        .route("/api/mall/redeem-code", post(mall::use_redemption_code))
        // Global System Settings (Super Admin)
        .route(
            "/api/system/settings",
            get(users::get_system_settings).put(users::update_system_settings),
        )
        .route("/api/system/login-security/ips", get(login_security::list_blocked_ips).post(login_security::set_ip_block))
        // Multi-User & Audit
        .route(
            "/api/users",
            get(users::list_users).post(users::create_user),
        )
        .route(
            "/api/users/:id",
            put(users::update_user).delete(users::delete_user),
        )
        .route("/api/users/:id/group-grants", get(users::list_group_grants))
        .route("/api/users/:id/group-grants/:group_id", put(users::grant_group).delete(users::revoke_group))
        .route("/api/users/telegram-group-requests", get(users::list_telegram_group_access_requests))
        .route("/api/users/telegram-group-requests/:group_id/:telegram_id", put(users::review_telegram_group_access_request))
        .route("/api/audit-logs", get(users::list_audit_logs))
        .with_state(state)
}
