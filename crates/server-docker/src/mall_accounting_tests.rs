use super::*;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::path::PathBuf;
use std::time::Duration;

async fn fixture(stock: i64, users: i64, balance: i64) -> (SqlitePool, PathBuf) {
    let path = std::env::temp_dir().join(format!("tagebot-mall-test-{}.sqlite", Uuid::new_v4()));
    let opts = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(15));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opts)
        .await
        .unwrap();
    sqlx::raw_sql(tagebot_core::INIT_SQL)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(tagebot_core::ENHANCEMENTS_SQL)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(tagebot_core::PHASE2_SQL)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../../../migrations/0006_mall_accounting.sql"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES('group','bot-1',101,1,1),('other','bot-2',102,1,1)")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO mall_items(id,group_id,title,cost_points,stock,created_at,updated_at) VALUES('item','group','test',10,?,1,1)")
        .bind(stock).execute(&pool).await.unwrap();
    for id in 1..=users {
        sqlx::query("INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES(?, 'group', ?, ?, 1, 1)")
            .bind(format!("member-{id}")).bind(id).bind(balance).execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO mall_cdkeys(id,item_id,group_id,code,status,created_at) VALUES('card','item','group','TEST-ONLY-CARD','available',1)")
        .execute(&pool).await.unwrap();
    (pool, path)
}

async fn scalar(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn cleanup(pool: SqlitePool, path: PathBuf) {
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn concurrent_checkouts_cannot_oversell_the_last_item_or_card() {
    let (pool, path) = fixture(1, 25, 100).await;
    let mut tasks = Vec::new();
    for id in 1..=25 {
        let pool = pool.clone();
        tasks.push(tokio::spawn(async move {
            redeem_mall_atomic(
                &pool,
                "bot-1",
                &format!("bot:callback-{id}"),
                "item",
                id,
                "test",
                123,
            )
            .await
            .unwrap()
        }));
    }
    let mut successes = 0;
    for task in tasks {
        match task.await.unwrap() {
            MallRedeemOutcome::Success {
                is_cdkey, replayed, ..
            } => {
                assert!(is_cdkey);
                assert!(!replayed);
                successes += 1;
            }
            MallRedeemOutcome::Unavailable => {}
            _ => panic!("unexpected checkout result"),
        }
    }
    assert_eq!(successes, 1);
    assert_eq!(
        scalar(&pool, "SELECT stock FROM mall_items WHERE id='item'").await,
        0
    );
    assert_eq!(
        scalar(&pool, "SELECT SUM(points) FROM group_members").await,
        2490
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM points_ledger WHERE delta=-10").await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_cdkeys WHERE status='claimed'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM mall_redemptions").await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='pending'"
        )
        .await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn identical_callback_is_idempotent_even_when_concurrent() {
    let (pool, path) = fixture(2, 2, 100).await;
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let pool = pool.clone();
        tasks.push(tokio::spawn(async move {
            redeem_mall_atomic(&pool, "bot-1", "bot:same-callback", "item", 1, "test", 123)
                .await
                .unwrap()
        }));
    }
    let mut first = 0;
    let mut ids = Vec::new();
    for task in tasks {
        match task.await.unwrap() {
            MallRedeemOutcome::Success {
                redemption,
                replayed,
                balance_after,
                ..
            } => {
                if !replayed {
                    first += 1;
                }
                assert_eq!(balance_after, 90);
                ids.push(redemption.id);
            }
            _ => panic!("expected successful or replayed checkout"),
        }
    }
    assert_eq!(first, 1);
    assert!(ids.iter().all(|id| id == &ids[0]));
    assert!(matches!(
        redeem_mall_atomic(&pool, "bot-1", "bot:same-callback", "item", 2, "test", 123).await,
        Err(AppError::Conflict(_))
    ));
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE tg_user_id=1").await,
        90
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 1);
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM mall_redemptions").await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn transaction_rolls_back_debit_stock_card_and_order_on_failure() {
    let (pool, path) = fixture(1, 1, 100).await;
    sqlx::raw_sql("CREATE TRIGGER inject_mall_failure BEFORE INSERT ON mall_redemption_requests BEGIN SELECT RAISE(ABORT, 'injected failure'); END;")
        .execute(&pool).await.unwrap();
    assert!(
        redeem_mall_atomic(&pool, "bot-1", "bot:failure", "item", 1, "test", 123)
            .await
            .is_err()
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE tg_user_id=1").await,
        100
    );
    assert_eq!(
        scalar(&pool, "SELECT stock FROM mall_items WHERE id='item'").await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_cdkeys WHERE status='available'"
        )
        .await,
        1
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 0);
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM mall_redemptions").await,
        0
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM mall_redemption_requests").await,
        0
    );
    sqlx::query("DROP TRIGGER inject_mall_failure")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        redeem_mall_atomic(&pool, "bot-1", "bot:failure", "item", 1, "test", 123)
            .await
            .unwrap(),
        MallRedeemOutcome::Success {
            replayed: false,
            ..
        }
    ));
    cleanup(pool, path).await;
}

#[tokio::test]
async fn insufficient_balance_does_not_reserve_anything() {
    let (pool, path) = fixture(1, 1, 9).await;
    assert!(matches!(
        redeem_mall_atomic(&pool, "bot-1", "bot:poor", "item", 1, "test", 123)
            .await
            .unwrap(),
        MallRedeemOutcome::Insufficient {
            required: 10,
            balance: 9
        }
    ));
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE tg_user_id=1").await,
        9
    );
    assert_eq!(
        scalar(&pool, "SELECT stock FROM mall_items WHERE id='item'").await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_cdkeys WHERE status='available'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM mall_redemptions").await,
        0
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn checkout_and_replay_require_owning_bot() {
    let (pool, path) = fixture(1, 1, 100).await;
    assert!(matches!(
        redeem_mall_atomic(&pool, "bot-2", "bot-2:wrong", "item", 1, "test", 123)
            .await
            .unwrap(),
        MallRedeemOutcome::Unavailable
    ));
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE tg_user_id=1").await,
        100
    );
    assert_eq!(
        scalar(&pool, "SELECT stock FROM mall_items WHERE id='item'").await,
        1
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 0);
    assert!(matches!(
        redeem_mall_atomic(&pool, "bot-1", "bot-1:correct", "item", 1, "test", 123)
            .await
            .unwrap(),
        MallRedeemOutcome::Success {
            replayed: false,
            ..
        }
    ));
    // A forged or accidentally reused request key must not expose another bot's order.
    assert!(matches!(
        redeem_mall_atomic(&pool, "bot-2", "bot-1:correct", "item", 1, "test", 123)
            .await
            .unwrap(),
        MallRedeemOutcome::Unavailable
    ));
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM mall_redemptions").await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn concurrent_voucher_verification_has_exactly_one_winner() {
    let (pool, path) = fixture(1, 1, 100).await;
    sqlx::query("DELETE FROM mall_cdkeys")
        .execute(&pool)
        .await
        .unwrap();
    let redemption = match redeem_mall_atomic(&pool, "bot-1", "bot:voucher", "item", 1, "test", 123)
        .await
        .unwrap()
    {
        MallRedeemOutcome::Success {
            redemption,
            is_cdkey: false,
            ..
        } => redemption,
        _ => panic!("expected manual voucher"),
    };
    let mut tasks = Vec::new();
    for i in 0..24 {
        let pool = pool.clone();
        let id = redemption.id.clone();
        tasks.push(tokio::spawn(async move {
            mark_mall_redemption_used(&pool, &id, &format!("operator-{i}"), 456)
                .await
                .unwrap()
        }));
    }
    let mut winners = 0;
    for task in tasks {
        if task.await.unwrap() {
            winners += 1;
        }
    }
    assert_eq!(winners, 1);
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_redemptions WHERE status='used' AND used_at=456"
        )
        .await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn recovery_is_scoped_to_bot_and_user_and_delivery_cannot_regress() {
    let (pool, path) = fixture(1, 1, 100).await;
    let order = match redeem_mall_atomic(&pool, "bot-1", "bot:delivery", "item", 1, "test", 123)
        .await
        .unwrap()
    {
        MallRedeemOutcome::Success { redemption, .. } => redemption,
        _ => panic!("expected successful checkout"),
    };
    sqlx::raw_sql("INSERT INTO mall_redemptions(id,item_id,group_id,tg_user_id,redeem_code,created_at) VALUES('foreign-bot','item','other',1,'OTHER-BOT',1),('foreign-user','item','group',2,'OTHER-USER',1)")
        .execute(&pool).await.unwrap();
    let own = list_user_redemptions(&pool, "bot-1", 1, 20).await.unwrap();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].id, order.id);
    assert_eq!(own[0].redeem_code, "TEST-ONLY-CARD");
    assert_eq!(
        list_user_redemptions(&pool, "bot-2", 1, 20).await.unwrap()[0].id,
        "foreign-bot"
    );
    assert_eq!(
        list_user_redemptions(&pool, "bot-1", 2, 20).await.unwrap()[0].id,
        "foreign-user"
    );
    assert!(list_user_redemptions(&pool, "unknown", 1, 20)
        .await
        .unwrap()
        .is_empty());
    mark_mall_delivery(&pool, "bot:delivery", false, 124)
        .await
        .unwrap();
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='pending'"
        )
        .await,
        1
    );
    mark_mall_delivery(&pool, "bot:delivery", true, 125)
        .await
        .unwrap();
    mark_mall_delivery(&pool, "bot:delivery", false, 126)
        .await
        .unwrap();
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='sent'"
        )
        .await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn recovered_orders_mark_only_selected_bot_and_user_and_roll_back_together() {
    let (pool, path) = fixture(-1, 2, 100).await;
    sqlx::raw_sql(
        "INSERT INTO mall_items(id,group_id,title,cost_points,stock,created_at,updated_at) \
         VALUES('other-item','other','other',10,-1,1,1); \
         INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) \
         VALUES('other-member','other',1,100,1,1);",
    )
    .execute(&pool)
    .await
    .unwrap();
    async fn order(pool: &SqlitePool, bot: &str, request: &str, item: &str, user: i64) -> String {
        match redeem_mall_atomic(pool, bot, request, item, user, "test", 123)
            .await
            .unwrap()
        {
            MallRedeemOutcome::Success { redemption, .. } => redemption.id,
            _ => panic!("expected successful redemption"),
        }
    }
    let selected = order(&pool, "bot-1", "bot-1:r1", "item", 1).await;
    let unselected = order(&pool, "bot-1", "bot-1:r2", "item", 1).await;
    let foreign_user = order(&pool, "bot-1", "bot-1:r3", "item", 2).await;
    let foreign_bot = order(&pool, "bot-2", "bot-2:r4", "other-item", 1).await;
    mark_user_redemptions_delivered(
        &pool,
        "bot-1",
        1,
        &[
            selected.clone(),
            foreign_user,
            foreign_bot,
            "missing".into(),
        ],
        200,
    )
    .await
    .unwrap();
    assert_eq!(scalar(&pool,"SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='sent' AND request_key='bot-1:r1'").await,1);
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='pending'"
        )
        .await,
        3
    );
    sqlx::raw_sql(
        "UPDATE mall_redemption_requests SET delivery_status='pending'; \
         CREATE TRIGGER reject_second_delivery BEFORE UPDATE ON mall_redemption_requests \
         WHEN NEW.request_key='bot-1:r2' BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        mark_user_redemptions_delivered(&pool, "bot-1", 1, &[selected, unselected], 201)
            .await
            .is_err()
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='sent'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM mall_redemption_requests WHERE delivery_status='pending'"
        )
        .await,
        4
    );
    cleanup(pool, path).await;
}
