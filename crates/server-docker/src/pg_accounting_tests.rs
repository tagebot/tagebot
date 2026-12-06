//! Explicit integration test against a disposable PostgreSQL database.
use crate::{pg_mall_accounting, pg_points_transfer, pg_redpacket_accounting, storage_postgres::PostgresStorage};
use sqlx::{postgres::PgPoolOptions, PgPool};
use teleops_core::models::{MallRedeemOutcome, RedPacket, RedPacketClaim};
use teleops_core::{error::AppError, traits::StorageRepo};
use uuid::Uuid;

async fn scalar(pool: &PgPool, sql: &str, group: &str) -> i64 {
    sqlx::query_scalar(sql).bind(group).fetch_one(pool).await.unwrap()
}

#[tokio::test]
#[ignore = "requires TEST_POSTGRES_URL pointing to a disposable database"]
async fn pg_accounting_concurrency() {
    let url = std::env::var("TEST_POSTGRES_URL").expect("set TEST_POSTGRES_URL to an isolated test database");
    let storage = PostgresStorage::connect(&url).await.unwrap();
    let pool = PgPoolOptions::new().max_connections(20).connect(&url).await.unwrap();
    let group = Uuid::new_v4().to_string();
    let bot = Uuid::new_v4().to_string();
    let item = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES($1,$2,1,1,1)")
        .bind(&group).bind(&bot).execute(&pool).await.unwrap();
    for user in 1..=21i64 {
        sqlx::query("INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES($1,$2,$3,$4,1,1)")
            .bind(Uuid::new_v4().to_string()).bind(&group).bind(user).bind(if user == 1 { 1000i64 } else { 100 }).execute(&pool).await.unwrap();
    }
    let packet = RedPacket { id: Uuid::new_v4().to_string(), bot_id: bot.clone(), group_id: group.clone(),
        tg_chat_id: -100, tg_message_id: 0, creator_tg_id: 1, creator_name: "creator".into(),
        packet_type: "equal".into(), password: String::new(), total_points: 100, remaining_points: 100,
        total_count: 5, remaining_count: 5, expires_at: 1000, status: "active".into(), created_at: 10 };
    let mut tasks = Vec::new();
    for _ in 0..12 {
        let p = packet.clone(); let db = pool.clone();
        tasks.push(tokio::spawn(async move { pg_redpacket_accounting::create_packet(&db, &p).await.unwrap() }));
    }
    let mut created = 0;
    for task in tasks { created += i32::from(task.await.unwrap()); }
    assert_eq!(created, 1);
    let mut tasks = Vec::new();
    for user in 2..=21i64 {
        let db = pool.clone(); let id = packet.id.clone();
        tasks.push(tokio::spawn(async move {
            let claim = RedPacketClaim { id: Uuid::new_v4().to_string(), packet_id: id.clone(), tg_user_id: user,
                display_name: "test".into(), amount: 1, created_at: 100 };
            pg_redpacket_accounting::claim_packet(&db, &id, &claim).await.unwrap()
        }));
    }
    let mut winners = 0; let mut total = 0;
    for task in tasks { if let Some((_, amount, _)) = task.await.unwrap() { winners += 1; total += amount; } }
    assert_eq!((winners, total), (5, 100));
    assert_eq!(scalar(&pool, "SELECT COALESCE(SUM(points),0)::bigint FROM group_members WHERE group_id=$1", &group).await, 3000);

    let mut expiring = packet.clone(); expiring.id = Uuid::new_v4().to_string();
    expiring.total_points = 70; expiring.remaining_points = 70; expiring.total_count = 7; expiring.remaining_count = 7;
    assert!(pg_redpacket_accounting::create_packet(&pool, &expiring).await.unwrap());
    let claim = RedPacketClaim { id: Uuid::new_v4().to_string(), packet_id: expiring.id.clone(), tg_user_id: 2,
        display_name: "test".into(), amount: 1, created_at: 100 };
    assert_eq!(pg_redpacket_accounting::claim_packet(&pool, &expiring.id, &claim).await.unwrap().unwrap().1, 10);
    let mut tasks = Vec::new();
    for _ in 0..10 { let db = pool.clone(); let id = expiring.id.clone(); tasks.push(tokio::spawn(async move {
        pg_redpacket_accounting::expire_packet(&db, &id, 1001).await.unwrap()
    })); }
    let mut refunds = Vec::new();
    for task in tasks { if let Some((_, amount)) = task.await.unwrap() { refunds.push(amount); } }
    assert_eq!(refunds, vec![60]);
    assert_eq!(scalar(&pool, "SELECT COALESCE(SUM(points),0)::bigint FROM group_members WHERE group_id=$1", &group).await, 3000);

    sqlx::query("INSERT INTO mall_items(id,group_id,title,cost_points,stock,created_at,updated_at) VALUES($1,$2,'test',10,1,1,1)")
        .bind(&item).bind(&group).execute(&pool).await.unwrap();
    let stale = storage.get_mall_item(&item).await.unwrap().unwrap();
    let mut tasks = Vec::new();
    for user in 2..=21i64 { let db = pool.clone(); let b = bot.clone(); let i = item.clone();
        tasks.push(tokio::spawn(async move { let request = format!("{b}:callback-{user}");
            let outcome = pg_mall_accounting::redeem_mall_atomic(&db, &b, &request, &i, user, "test", 123).await.unwrap();
            (user, request, outcome)
        })); }
    let mut winner = None;
    for task in tasks { let (user, request, outcome) = task.await.unwrap(); match outcome {
        MallRedeemOutcome::Success { replayed: false, .. } => { assert!(winner.is_none()); winner = Some((user, request)); },
        MallRedeemOutcome::Unavailable => {}, _ => panic!("unexpected checkout outcome"),
    }}
    let (user, request) = winner.expect("one checkout must succeed");
    assert!(matches!(pg_mall_accounting::redeem_mall_atomic(&pool, &bot, &request, &item, user, "test", 123).await.unwrap(),
        MallRedeemOutcome::Success { replayed: true, .. }));
    assert_eq!(scalar(&pool, "SELECT COALESCE(SUM(points),0)::bigint FROM group_members WHERE group_id=$1", &group).await, 2990);
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM mall_redemptions WHERE group_id=$1", &group).await, 1);
    let mut edit = stale.clone(); edit.title = "new title".into();
    assert!(matches!(storage.update_mall_item(&edit, &stale).await, Err(AppError::Conflict(_))));
    let current = storage.get_mall_item(&item).await.unwrap().unwrap();
    assert_eq!(current.stock, 0);
    let mut retry = current.clone(); retry.title = "new title".into();
    storage.update_mall_item(&retry, &current).await.unwrap();
    let saved = storage.get_mall_item(&item).await.unwrap().unwrap();
    assert_eq!((saved.stock, saved.title.as_str()), (0, "new title"));

    for (user, balance) in [(10001i64, 1000i64), (10002, 75)] {
        sqlx::query("INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES($1,$2,$3,$4,1,1)")
            .bind(Uuid::new_v4().to_string()).bind(&group).bind(user).bind(balance).execute(&pool).await.unwrap();
    }
    let request = Uuid::new_v4().to_string();
    let mut tasks = Vec::new();
    for _ in 0..12 { let db = pool.clone(); let g = group.clone(); let r = request.clone();
        tasks.push(tokio::spawn(async move { pg_points_transfer::transfer_points(&db, &g, 10001, 10002, 10, "op", "operator", &r, 200).await.unwrap() })); }
    for task in tasks { assert_eq!(task.await.unwrap(), (900, 975)); }
    assert_eq!(scalar(&pool, "SELECT points FROM group_members WHERE group_id=$1 AND tg_user_id=10001", &group).await, 0);
    assert_eq!(scalar(&pool, "SELECT points FROM group_members WHERE group_id=$1 AND tg_user_id=10002", &group).await, 975);
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_transfers WHERE group_id=$1", &group).await, 1);
}
