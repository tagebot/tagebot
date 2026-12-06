use sqlx::PgPool;
use teleops_core::error::{AppError, AppResult};

// SQLx records applied versions and checksums and serializes migrations with a
// PostgreSQL advisory lock. This directory is intentionally independent of
// SQLite/D1 migrations: PostgreSQL IDs, balances and timestamps use BIGINT.
pub async fn migrate(pool: &PgPool) -> AppResult<()> {
    sqlx::migrate!("../../migrations-postgres")
        .run(pool)
        .await
        .map_err(|error| AppError::Storage(format!("PostgreSQL migration failed: {error}")))
}
