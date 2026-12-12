use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
    #[error("Forbidden: {0}")]
    Forbidden(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Bad request: {0}")]
    BadRequest(String),
    #[error("Conflict: {0}")]
    Conflict(String),
    #[error("Too many requests: {0}")]
    RateLimited(String, u64),
    #[error("Storage error: {0}")]
    Storage(String),
    #[error("Telegram API error: {0}")]
    Telegram(String),
    #[error("Crypto error: {0}")]
    Crypto(String),
    #[error("Internal error: {0}")]
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, msg) = match &self {
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "UNAUTHORIZED", m.clone()),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, "FORBIDDEN", m.clone()),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, "NOT_FOUND", m.clone()),
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, "BAD_REQUEST", m.clone()),
            AppError::Conflict(m) => (StatusCode::CONFLICT, "CONFLICT", m.clone()),
            AppError::RateLimited(m, retry_after) => {
                let mut response = (StatusCode::TOO_MANY_REQUESTS, Json(json!({ "ok": false, "code": "RATE_LIMITED", "error": m }))).into_response();
                if let Ok(value) = axum::http::HeaderValue::from_str(&retry_after.to_string()) {
                    response.headers_mut().insert(axum::http::header::RETRY_AFTER, value);
                }
                return response;
            }
            AppError::Telegram(m) => (StatusCode::BAD_GATEWAY, "TELEGRAM_ERROR", m.clone()),
            AppError::Storage(m) | AppError::Crypto(m) | AppError::Internal(m) => {
                tracing::error!(error = %self, "Internal server error");
                (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", m.clone())
            }
        };

        (
            status,
            Json(json!({
                "ok": false,
                "code": code,
                "error": msg,
            })),
        )
            .into_response()
    }
}
