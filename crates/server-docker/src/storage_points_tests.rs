use super::*;
use std::sync::Arc;
use tokio::task::JoinSet;

fn entry(id: &str, delta: i64) -> PointsLedger {
    PointsLedger {
        id: id.into(),
        group_id: "test-group".into(),
        tg_user_id: 42,
        delta,
        balance_after: 0,
        source: "test".into(),
        remark: "test operation".into(),
        created_at: 1,
    }
}

async fn fixture() -> (Arc<SqliteStorage>, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("tagebot-points-{}.db", Uuid::new_v4()));
    let repo = SqliteStorage::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../migrations/0007_points_message_events.sql"
    ))
    .execute(&repo.pool)
    .await
    .unwrap();
    (Arc::new(repo), path)
}

#[tokio::test]
async fn chat_charge_is_idempotent_transactional_and_isolated_from_awards() {
    let (repo, path) = fixture().await;
    repo.atomic_adjust_points(&entry("seed-charge", 10)).await.unwrap();
    let charge = PointsLedger { id:"chat-cost:test-group:55".into(), delta:-6,
        source:"chat_cost".into(), remark:"发言积分消耗".into(), ..entry("ignored", 0) };
    let mut tasks = JoinSet::new();
    for _ in 0..12 {
        let repo = repo.clone(); let charge = charge.clone();
        tasks.spawn(async move { repo.atomic_charge_message(&charge).await });
    }
    while let Some(result) = tasks.join_next().await { assert_eq!(result.unwrap().unwrap(), Some(4)); }
    assert_eq!(repo.get_member("test-group",42).await.unwrap().unwrap().points,4);
    assert_eq!(repo.list_points_ledger("test-group", Some(42), 100).await.unwrap().len(),2);

    // The reward for the same Telegram message uses a different key.
    let reward = PointsLedger { id:"message:test-group:55".into(), delta:1, ..entry("ignored",0) };
    repo.atomic_award_message_points(&reward,"2026-12-06",0,10).await.unwrap();
    assert_eq!(repo.get_member("test-group",42).await.unwrap().unwrap().points,5);
    assert_eq!(repo.atomic_charge_message(&charge).await.unwrap(),Some(5));

    // A rejected message remains rejected after a later top-up; it cannot
    // suddenly charge on a delayed duplicate delivery.
    let denied = PointsLedger { id:"chat-cost:test-group:56".into(), delta:-6, ..charge.clone() };
    assert_eq!(repo.atomic_charge_message(&denied).await.unwrap(),None);
    repo.atomic_adjust_points(&entry("later-topup", 10)).await.unwrap();
    assert_eq!(repo.atomic_charge_message(&denied).await.unwrap(),None);
    assert_eq!(repo.get_member("test-group",42).await.unwrap().unwrap().points,15);

    // An aborted ledger write rolls the debit and its deduplication marker back.
    sqlx::query("CREATE TRIGGER reject_charge BEFORE INSERT ON points_ledger WHEN NEW.source='chat_cost' BEGIN SELECT RAISE(ABORT, 'injected failure'); END")
        .execute(&repo.pool).await.unwrap();
    let failed = PointsLedger { id:"chat-cost:test-group:57".into(), delta:-2, ..charge.clone() };
    assert!(repo.atomic_charge_message(&failed).await.is_err());
    assert_eq!(repo.get_member("test-group",42).await.unwrap().unwrap().points,15);
    let n:i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_message_events WHERE id = ?").bind(&failed.id).fetch_one(&repo.pool).await.unwrap();
    assert_eq!(n,0);
    sqlx::query("DROP TRIGGER reject_charge").execute(&repo.pool).await.unwrap();
    let other_seed = PointsLedger { group_id:"other-group".into(), ..entry("other-seed",10) };
    repo.atomic_adjust_points(&other_seed).await.unwrap();
    let other_charge = PointsLedger { id:"chat-cost:other-group:55".into(), group_id:"other-group".into(), ..charge.clone() };
    assert_eq!(repo.atomic_charge_message(&other_charge).await.unwrap(),Some(4));
    assert_eq!(repo.get_member("test-group",42).await.unwrap().unwrap().points,15);
    let a = PointsLedger { id:"chat-cost:test-group:58".into(), delta:-10, ..charge.clone() };
    let b = PointsLedger { id:"chat-cost:test-group:59".into(), delta:-10, ..charge.clone() };
    let (a,b) = tokio::join!(repo.atomic_charge_message(&a),repo.atomic_charge_message(&b));
    assert_eq!([a.unwrap().is_some(),b.unwrap().is_some()].into_iter().filter(|v|*v).count(),1);
    assert_eq!(repo.get_member("test-group",42).await.unwrap().unwrap().points,5);
    drop(repo); let _ = std::fs::remove_file(path);
}

fn checkin(id: &str, date: &str, is_makeup: bool) -> CheckinRecord {
    CheckinRecord {
        id: id.into(),
        group_id: "test-group".into(),
        tg_user_id: 42,
        checkin_date: date.into(),
        is_makeup,
        points_earned: 10,
        created_at: 100,
    }
}

#[tokio::test]
async fn concurrent_checkin_and_makeup_are_unique_and_transactional() {
    let (repo, path) = fixture().await;
    let mut tasks = JoinSet::new();
    for i in 0..20 {
        let repo = repo.clone();
        tasks.spawn(async move {
            repo.atomic_award_checkin(
                &checkin(&format!("checkin-{i}"), "2026-12-06", false),
                "2026-12-06",
                "2026-12-05",
                3,
                9,
            )
            .await
        });
    }
    let mut awarded = 0;
    while let Some(result) = tasks.join_next().await {
        if let Some((member, amount)) = result.unwrap().unwrap() {
            assert_eq!((member.points, member.total_checkins, amount), (10, 1, 10));
            awarded += 1;
        }
    }
    assert_eq!(awarded, 1);
    sqlx::query("CREATE TRIGGER reject_checkin_ledger BEFORE INSERT ON points_ledger BEGIN SELECT RAISE(ABORT, 'injected failure'); END")
        .execute(&repo.pool).await.unwrap();
    assert!(repo
        .atomic_award_checkin(
            &checkin("failed-makeup", "2026-12-05", true),
            "2026-12-06",
            "",
            0,
            0
        )
        .await
        .is_err());
    assert_eq!(
        repo.get_member("test-group", 42)
            .await
            .unwrap()
            .unwrap()
            .points,
        10
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM checkin_records WHERE checkin_date = '2026-12-05'",
    )
    .fetch_one(&repo.pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
    sqlx::query("DROP TRIGGER reject_checkin_ledger")
        .execute(&repo.pool)
        .await
        .unwrap();
    let (member, earned) = repo
        .atomic_award_checkin(
            &checkin("makeup", "2026-12-05", true),
            "2026-12-06",
            "",
            0,
            0,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            member.points,
            member.total_checkins,
            member.checkin_streak,
            earned
        ),
        (20, 2, 2, 10)
    );
    assert!(repo
        .atomic_award_checkin(
            &checkin("makeup-retry", "2026-12-05", true),
            "2026-12-06",
            "",
            0,
            0
        )
        .await
        .unwrap()
        .is_none());
    let (count, sum): (i64, i64) = sqlx::query_as("SELECT COUNT(*), SUM(delta) FROM points_ledger")
        .fetch_one(&repo.pool)
        .await
        .unwrap();
    assert_eq!((count, sum), (2, 20));
    cleanup(repo, path).await;
}

#[tokio::test]
async fn message_awards_enforce_cap_and_deduplicate_even_skipped_events() {
    let (repo, path) = fixture().await;
    let mut tasks = JoinSet::new();
    for i in 0..20 {
        let repo = repo.clone();
        tasks.spawn(async move {
            repo.atomic_award_message_points(
                &entry(&format!("message-{i}"), 3),
                "2026-12-06",
                0,
                10,
            )
            .await
        });
    }
    for _ in 0..20 {
        let repo = repo.clone();
        tasks.spawn(async move {
            repo.atomic_award_message_points(&entry("same-message", 3), "2026-12-06", 0, 10)
                .await
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap().unwrap();
    }
    let member = repo.get_member("test-group", 42).await.unwrap().unwrap();
    assert_eq!(
        (member.points, member.daily_msg_points, member.message_count),
        (10, 10, 21)
    );
    let (events, sum): (i64, i64) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM points_message_events), (SELECT SUM(delta) FROM points_ledger)")
        .fetch_one(&repo.pool).await.unwrap();
    assert_eq!((events, sum), (21, 10));
    let skipped = entry("skipped-message", 3);
    assert_eq!(
        repo.atomic_award_message_points(&skipped, "2026-12-06", 0, 10)
            .await
            .unwrap()
            .points,
        10
    );
    // A retry on a later day is still the same original message.
    let member = repo
        .atomic_award_message_points(&skipped, "2026-12-07", 0, 10)
        .await
        .unwrap();
    assert_eq!((member.points, member.message_count), (10, 22));
    cleanup(repo, path).await;
}

#[tokio::test]
async fn failed_message_ledger_does_not_consume_event_or_update_counters() {
    let (repo, path) = fixture().await;
    sqlx::query("CREATE TRIGGER reject_message_ledger BEFORE INSERT ON points_ledger BEGIN SELECT RAISE(ABORT, 'injected failure'); END")
        .execute(&repo.pool).await.unwrap();
    let operation = entry("retryable-message", 3);
    assert!(repo
        .atomic_award_message_points(&operation, "2026-12-06", 0, 10)
        .await
        .is_err());
    assert!(repo.get_member("test-group", 42).await.unwrap().is_none());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_message_events")
        .fetch_one(&repo.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    sqlx::query("DROP TRIGGER reject_message_ledger")
        .execute(&repo.pool)
        .await
        .unwrap();
    let saved = repo
        .atomic_award_message_points(&operation, "2026-12-06", 0, 10)
        .await
        .unwrap();
    assert_eq!((saved.points, saved.message_count), (3, 1));
    cleanup(repo, path).await;
}

async fn cleanup(repo: Arc<SqliteStorage>, path: std::path::PathBuf) {
    repo.pool.close().await;
    drop(repo);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn concurrent_debits_and_retries_keep_balance_and_ledger_consistent() {
    let (repo, path) = fixture().await;
    assert_eq!(
        repo.atomic_adjust_points(&entry("seed", 40)).await.unwrap(),
        40
    );
    let stale = repo.get_member("test-group", 42).await.unwrap().unwrap();
    let mut tasks = JoinSet::new();
    for i in 0..60 {
        let repo = repo.clone();
        tasks.spawn(async move {
            repo.atomic_adjust_points(&entry(&format!("debit-{i}"), -1))
                .await
        });
    }
    let mut successes = 0;
    while let Some(result) = tasks.join_next().await {
        match result.unwrap() {
            Ok(_) => successes += 1,
            Err(AppError::BadRequest(_)) => {}
            Err(e) => panic!("unexpected debit error: {e}"),
        }
    }
    assert_eq!(successes, 40);
    assert_eq!(
        repo.get_member("test-group", 42)
            .await
            .unwrap()
            .unwrap()
            .points,
        0
    );
    // Metadata saves using a snapshot from before the debits must not restore points.
    repo.update_member(&stale).await.unwrap();
    assert_eq!(
        repo.get_member("test-group", 42)
            .await
            .unwrap()
            .unwrap()
            .points,
        0
    );
    let (count, sum): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), SUM(delta) FROM points_ledger WHERE group_id = ? AND tg_user_id = ?",
    )
    .bind("test-group")
    .bind(42_i64)
    .fetch_one(&repo.pool)
    .await
    .unwrap();
    assert_eq!((count, sum), (41, 0));

    let mut tasks = JoinSet::new();
    for _ in 0..20 {
        let repo = repo.clone();
        tasks.spawn(async move { repo.atomic_adjust_points(&entry("same-operation", 5)).await });
    }
    while let Some(result) = tasks.join_next().await {
        assert_eq!(result.unwrap().unwrap(), 5);
    }
    assert!(matches!(
        repo.atomic_adjust_points(&entry("same-operation", 6)).await,
        Err(AppError::Conflict(_))
    ));
    assert_eq!(
        repo.get_member("test-group", 42)
            .await
            .unwrap()
            .unwrap()
            .points,
        5
    );
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger WHERE id = 'same-operation'")
            .fetch_one(&repo.pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    cleanup(repo, path).await;
}

#[tokio::test]
async fn ledger_write_failure_and_integer_overflow_roll_back_everything() {
    let (repo, path) = fixture().await;
    sqlx::query("CREATE TRIGGER reject_test_ledger BEFORE INSERT ON points_ledger BEGIN SELECT RAISE(ABORT, 'injected failure'); END")
        .execute(&repo.pool).await.unwrap();
    assert!(repo
        .atomic_adjust_points(&entry("failed", 10))
        .await
        .is_err());
    assert!(repo.get_member("test-group", 42).await.unwrap().is_none());
    sqlx::query("DROP TRIGGER reject_test_ledger")
        .execute(&repo.pool)
        .await
        .unwrap();
    assert_eq!(
        repo.atomic_adjust_points(&entry("max", i64::MAX))
            .await
            .unwrap(),
        i64::MAX
    );
    assert!(matches!(
        repo.atomic_adjust_points(&entry("overflow", 1)).await,
        Err(AppError::BadRequest(_))
    ));
    assert_eq!(
        repo.get_member("test-group", 42)
            .await
            .unwrap()
            .unwrap()
            .points,
        i64::MAX
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger")
        .fetch_one(&repo.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    cleanup(repo, path).await;
}
