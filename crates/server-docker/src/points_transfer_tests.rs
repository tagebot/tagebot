use super::*;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::time::Duration;
use teleops_core::INIT_SQL;

async fn fixture() -> (SqlitePool, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("teleops-transfer-{}.sqlite", Uuid::new_v4()));
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(15));
    let pool = SqlitePoolOptions::new()
        .max_connections(12)
        .connect_with(options)
        .await
        .unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&pool).await.unwrap();
    sqlx::raw_sql(include_str!(
        "../../../migrations/0008_points_transfers.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql("INSERT INTO group_members (id, group_id, tg_user_id, points, total_checkins, checkin_streak, message_count, joined_at, updated_at) VALUES ('old','g',1,1000,6,5,20,1,1), ('new','g',2,75,4,2,5,1,1);")
        .execute(&pool).await.unwrap();
    (pool, path)
}

async fn cleanup(pool: SqlitePool, path: std::path::PathBuf) {
    pool.close().await;
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{}-wal", path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", path.display()));
}

async fn scalar(pool: &SqlitePool, query: &str) -> i64 {
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn transfer_migrates_balances_statistics_fee_and_audit_once() {
    let (pool, path) = fixture().await;
    assert_eq!(
        transfer_points(
            &pool,
            "g",
            1,
            2,
            10,
            "operator-id",
            "operator",
            "request-1",
            100
        )
        .await
        .unwrap(),
        (900, 975)
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='old'").await,
        0
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='new'").await,
        975
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT total_checkins FROM group_members WHERE id='old'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT checkin_streak FROM group_members WHERE id='old'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT message_count FROM group_members WHERE id='old'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT total_checkins FROM group_members WHERE id='new'"
        )
        .await,
        10
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT checkin_streak FROM group_members WHERE id='new'"
        )
        .await,
        5
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT message_count FROM group_members WHERE id='new'"
        )
        .await,
        25
    );
    assert_eq!(
        scalar(&pool, "SELECT SUM(delta) FROM points_ledger").await,
        -100
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 2);
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM points_transfers").await,
        1
    );
    assert_eq!(
        scalar(&pool, "SELECT fee_points FROM points_transfers").await,
        100
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM audit_logs WHERE action='member.points_inherit'"
        )
        .await,
        1
    );
    // The same request must not transfer points earned after the first commit.
    sqlx::query("UPDATE group_members SET points=200 WHERE id='old'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        transfer_points(
            &pool,
            "g",
            1,
            2,
            10,
            "operator-id",
            "operator",
            "request-1",
            200
        )
        .await
        .unwrap(),
        (900, 975)
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='old'").await,
        200
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='new'").await,
        975
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 2);
    assert!(matches!(
        transfer_points(
            &pool,
            "g",
            1,
            2,
            11,
            "operator-id",
            "operator",
            "request-1",
            200
        )
        .await,
        Err(AppError::Conflict(_))
    ));
    cleanup(pool, path).await;
}

#[tokio::test]
async fn concurrent_same_request_returns_same_result_without_duplicate_ledger() {
    let (pool, path) = fixture().await;
    let first = pool.clone();
    let second = pool.clone();
    let (a, b) = tokio::join!(
        async move {
            transfer_points(&first, "g", 1, 2, 10, "op", "operator", "same-request", 100).await
        },
        async move {
            transfer_points(
                &second,
                "g",
                1,
                2,
                10,
                "op",
                "operator",
                "same-request",
                100,
            )
            .await
        },
    );
    assert_eq!(a.unwrap(), (900, 975));
    assert_eq!(b.unwrap(), (900, 975));
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM points_transfers").await,
        1
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 2);
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM audit_logs").await, 1);
    cleanup(pool, path).await;
}

#[tokio::test]
async fn concurrent_distinct_requests_cannot_transfer_the_same_source_twice() {
    let (pool, path) = fixture().await;
    let first = pool.clone();
    let second = pool.clone();
    let (a, b) = tokio::join!(
        async move { transfer_points(&first, "g", 1, 2, 10, "op", "operator", "request-a", 100).await },
        async move { transfer_points(&second, "g", 1, 2, 10, "op", "operator", "request-b", 100).await },
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='old'").await,
        0
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='new'").await,
        975
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM points_transfers").await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn failed_audit_rolls_back_balances_statistics_and_ledger() {
    let (pool, path) = fixture().await;
    sqlx::raw_sql("CREATE TRIGGER fail_audit BEFORE INSERT ON audit_logs BEGIN SELECT RAISE(ABORT,'injected failure'); END;")
        .execute(&pool).await.unwrap();
    assert!(
        transfer_points(&pool, "g", 1, 2, 10, "op", "operator", "request-a", 100)
            .await
            .is_err()
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='old'").await,
        1000
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='new'").await,
        75
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT total_checkins FROM group_members WHERE id='old'"
        )
        .await,
        6
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT total_checkins FROM group_members WHERE id='new'"
        )
        .await,
        4
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 0);
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM points_transfers").await,
        0
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn overflow_and_invalid_requests_leave_the_accounts_unchanged() {
    let (pool, path) = fixture().await;
    sqlx::query("UPDATE group_members SET points=? WHERE id='new'")
        .bind(i64::MAX)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        transfer_points(&pool, "g", 1, 2, 10, "op", "operator", "request-a", 100).await,
        Err(AppError::Conflict(_))
    ));
    assert!(matches!(
        transfer_points(&pool, "g", 1, 2, 101, "op", "operator", "request-b", 100).await,
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        transfer_points(&pool, "g", 1, 1, 0, "op", "operator", "request-c", 100).await,
        Err(AppError::BadRequest(_))
    ));
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='old'").await,
        1000
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='new'").await,
        i64::MAX
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 0);
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM points_transfers").await,
        0
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn hundred_percent_fee_and_new_target_are_handled_without_overflow() {
    let (pool, path) = fixture().await;
    let (transferred, new_balance) =
        transfer_points(&pool, "g", 1, 3, 100, "op", "operator", "request-zero", 100)
            .await
            .unwrap();
    assert_eq!((transferred, new_balance), (0, 0));
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='old'").await,
        0
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM group_members WHERE tg_user_id=3"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(&pool, "SELECT fee_points FROM points_transfers").await,
        1000
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 2);
    cleanup(pool, path).await;
}
