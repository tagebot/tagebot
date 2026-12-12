mod http_cf;
mod storage_d1;

use crate::http_cf::CfHttpClient;
use crate::storage_d1::D1Storage;
use std::sync::Arc;
use tagebot_core::api::build_api_router;
use tagebot_core::engine::scheduler::run_due_jobs;
use tagebot_core::state::AppState;
use tower_service::Service;
use worker::*;

fn build_state(env: &Env) -> Result<AppState> {
    let db = env.d1("DB")?;
    let app_secret = env
        .secret("APP_SECRET")
        .or_else(|_| env.var("APP_SECRET"))
        .map(|v| v.to_string())
        .map_err(|_| Error::RustError("APP_SECRET is required; existing installations must keep their current key".into()))?;
    if app_secret.trim().is_empty()
        || app_secret.trim() == "CHANGE_ME_TO_A_UNIQUE_RANDOM_SECRET"
    {
        return Err(Error::RustError(
            "APP_SECRET must be set to a unique secret; do not use the example placeholder".into(),
        ));
    }
    let public_url = env
        .var("PUBLIC_URL")
        .map(|v| v.to_string())
        .unwrap_or_default();

    Ok(AppState {
        storage: Arc::new(D1Storage::new(db)),
        http: Arc::new(CfHttpClient::new()),
        app_secret,
        public_url,
    })
}

#[event(fetch)]
async fn fetch(
    req: HttpRequest,
    env: Env,
    _ctx: Context,
) -> Result<axum::http::Response<axum::body::Body>> {
    let state = build_state(&env)?;
    let mut router = build_api_router(state);
    Ok(router.call(req).await?)
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    if let Ok(state) = build_state(&env) {
        if let Err(e) = run_due_jobs(&state).await {
            console_error!("TegetBot scheduled job error: {e}");
        }
        if let Err(e) = tagebot_core::engine::scheduler::run_due_level_jobs(&state).await {
            console_error!("TegetBot level tag job error: {e}");
        }
        if let Err(e) = tagebot_core::engine::curfew::run_schedules(&state).await {
            console_error!("TegetBot curfew job error: {e}");
        }
    }
}
