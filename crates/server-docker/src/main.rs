mod http_reqwest;
mod mall_accounting;
mod pg_mall_accounting;
mod pg_points_transfer;
mod pg_redpacket_accounting;
mod points_transfer;
mod postgres_migrations;
mod redpacket_accounting;
mod storage_postgres;
mod storage_sqlite;

#[cfg(test)]
mod admin_dm_tests;
#[cfg(test)]
mod admin_group_tests;
#[cfg(test)]
mod moderation_security_tests;
#[cfg(test)]
mod pg_accounting_tests;
#[cfg(test)]
mod bot_reception_tests;
#[cfg(test)]
mod checkin_engine_tests;
#[cfg(test)]
mod group_sync_tests;
#[cfg(test)]
mod level_tag_tests;
#[cfg(test)]
mod lottery_join_tests;
#[cfg(test)]
mod lottery_redemption_tests;
#[cfg(test)]
mod report_engine_tests;
#[cfg(test)]
mod force_sub_tests;
#[cfg(test)]
mod requested_features_tests;

use crate::http_reqwest::ReqwestHttpClient;
use crate::storage_sqlite::SqliteStorage;
use crate::storage_postgres::PostgresStorage;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tagebot_core::api::build_api_router;
use tagebot_core::engine::process_update;
use tagebot_core::engine::scheduler::run_due_jobs;
use tagebot_core::state::AppState;
use tagebot_core::traits::StorageRepo;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tracing_subscriber::EnvFilter;

fn forwarded_client_ip(headers: &axum::http::HeaderMap) -> Option<String> {
    for name in ["cf-connecting-ip", "x-real-ip", "x-forwarded-for"] {
        let Some(value) = headers.get(name).and_then(|value| value.to_str().ok()) else { continue; };
        let Some(ip) = value.split(',').next().unwrap_or_default().trim().parse::<std::net::IpAddr>().ok() else { continue; };
        return Some(ip.to_string());
    }
    None
}

async fn attach_client_ip(
    mut request: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let trust_proxy = std::env::var("TRUST_PROXY_HEADERS")
        .is_ok_and(|value| value.eq_ignore_ascii_case("true"));
    let forwarded = trust_proxy.then(|| forwarded_client_ip(request.headers())).flatten();
    let peer = request.extensions().get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|address| address.0.ip().to_string());
    let ip = forwarded.or(peer).unwrap_or_else(|| "unknown".into());
    request.extensions_mut().insert(tagebot_core::api::login_security::ClientIp(ip));
    next.run(request).await
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let listen_addr = std::env::var("LISTEN_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://data/teleops.db".into());
    let app_secret = std::env::var("APP_SECRET")
        .expect("APP_SECRET is required; existing installations must keep their current key");
    assert!(!app_secret.trim().is_empty(), "APP_SECRET must not be empty");
    if app_secret.len() < 32 {
        tracing::warn!("APP_SECRET is shorter than 32 bytes; plan a safe key rotation");
    }
    let public_url = std::env::var("PUBLIC_URL").unwrap_or_default();
    let static_dir = std::env::var("STATIC_DIR").unwrap_or_else(|_| "./web/dist".into());

    // Ensure parent dir for sqlite exists
    if let Some(path_part) = database_url.strip_prefix("sqlite://") {
        if let Some(parent) = PathBuf::from(path_part).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
    }

    let storage: Arc<dyn StorageRepo> = if database_url.starts_with("postgres://")
        || database_url.starts_with("postgresql://")
    {
        Arc::new(PostgresStorage::connect(&database_url).await
            .expect("Failed to connect or migrate PostgreSQL database"))
    } else if database_url.starts_with("sqlite:") {
        Arc::new(SqliteStorage::connect(&database_url).await
            .expect("Failed to connect SQLite database"))
    } else {
        panic!("DATABASE_URL must use sqlite://, postgres:// or postgresql://");
    };
    let http = Arc::new(ReqwestHttpClient::new());

    let state = AppState {
        storage,
        http,
        app_secret,
        public_url,
    };

    // Spawn unified background scheduler (every 5 seconds)
    let sched_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;
            if let Err(e) = run_due_jobs(&sched_state).await {
                tracing::warn!(error = %e, "Scheduler tick error");
            }
        }
    });

    // Spawn polling worker for bots configured in 'polling' mode
    let poll_state = state.clone();
    tokio::spawn(async move {
        let mut offsets: HashMap<String, i64> = HashMap::new();
        loop {
            if let Ok(bots) = poll_state.storage.list_bots(None).await {
                let polling_bots: Vec<_> = bots
                    .into_iter()
                    .filter(|b| b.is_active && b.mode == "polling")
                    .collect();

                if polling_bots.is_empty() {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                }

                for bot in polling_bots {
                    if let Ok(tg) = poll_state.tg_client(&bot) {
                        let offset = *offsets.get(&bot.id).unwrap_or(&0);
                        match tg.get_updates(offset, 5).await {
                            Ok(updates) => {
                                for u in updates {
                                    let update_id = u.update_id;
                                    let retry_on_failure = u.is_group_lifecycle();
                                    if let Err(e) = process_update(&poll_state, &bot, u).await {
                                        tracing::warn!(bot_id = %bot.id, error = %e, "Polling update error");
                                        if retry_on_failure {
                                            // Stop this batch before acknowledging this update
                                            // or any later update; Telegram will return it again.
                                            tokio::time::sleep(Duration::from_secs(2)).await;
                                            break;
                                        }
                                    }
                                    offsets.insert(bot.id.clone(), update_id + 1);
                                }
                            }
                            Err(e) => {
                                tracing::warn!(bot_id = %bot.id, error = %e, "getUpdates failed");
                                tokio::time::sleep(Duration::from_secs(2)).await;
                            }
                        }
                    }
                }
            } else {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    });

    let tag_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;
            if let Err(error) = tagebot_core::engine::scheduler::run_due_level_jobs(&tag_state).await {
                tracing::warn!(error=%error,"Level tag worker failed");
            }
        }
    });

    let curfew_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop { interval.tick().await; if let Err(error)=tagebot_core::engine::curfew::run_schedules(&curfew_state).await { tracing::warn!(error=%error,"Curfew scheduler failed"); } }
    });

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let api_router = build_api_router(state).layer(axum::middleware::from_fn(attach_client_ip));

    let index_file = PathBuf::from(&static_dir).join("index.html");
    let app = if index_file.exists() {
        tracing::info!(static_dir = %static_dir, "Serving WebUI static assets");
        api_router
            .fallback_service(ServeDir::new(&static_dir).not_found_service(ServeFile::new(index_file)))
            .layer(cors)
    } else {
        tracing::info!("Static WebUI directory not found, running in API-only mode");
        api_router.layer(cors)
    };

    tracing::info!(addr = %listen_addr, "TegetBot server listening");
    let listener = tokio::net::TcpListener::bind(&listen_addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .await
        .expect("Server error");
}
