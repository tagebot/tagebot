use super::*;
use sqlx::sqlite::SqliteConnectOptions;

#[tokio::test]
async fn duplicate_verified_bot_id_blocks_migration_without_removing_records() {
    let path = std::env::temp_dir().join(format!("tagebot-duplicate-bots-{}.db", Uuid::new_v4()));
    let opts = SqliteConnectOptions::new().filename(&path).create_if_missing(true);
    let old = SqlitePoolOptions::new().max_connections(1).connect_with(opts).await.unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&old).await.unwrap();
    sqlx::query("INSERT INTO bots(id,owner_user_id,name,tg_bot_id,token_encrypted,webhook_secret,created_at,updated_at) VALUES('a','a','A',999,'x','s',1,1),('b','b','B',999,'x','s',1,1)").execute(&old).await.unwrap();
    old.close().await;
    let url = format!("sqlite://{}",path.display());
    assert!(matches!(SqliteStorage::connect(&url).await,Err(AppError::Storage(message)) if message.contains("migration 0010")));
    let db = SqlitePoolOptions::new().max_connections(1).connect(&url).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bots WHERE tg_bot_id=999").fetch_one(&db).await.unwrap();
    assert_eq!(count,2);
    db.close().await; let _ = std::fs::remove_file(path);
}

/// Exercises the actual production startup migration on a disposable database
/// containing the previous five schema versions and representative old data.
#[tokio::test]
async fn upgrading_legacy_database_preserves_accounting_data_and_is_repeatable() {
    let path = std::env::temp_dir().join(format!("tagebot-upgrade-{}.db", Uuid::new_v4()));
    let opts = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let old = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    for sql in [
        INIT_SQL,
        ENHANCEMENTS_SQL,
        PHASE1_SQL,
        PHASE2_SQL,
        PHASE3_SQL,
    ] {
        sqlx::raw_sql(sql).execute(&old).await.unwrap();
    }
    sqlx::raw_sql(r#"
        INSERT INTO bots (id,owner_user_id,name,token_encrypted,webhook_secret,created_at,updated_at)
            VALUES ('old-bot','old-owner','Legacy Bot','ciphertext','secret',100,100);
        INSERT INTO groups (id,bot_id,tg_chat_id,title,created_at,updated_at)
            VALUES ('old-group','old-bot',-1001,'Legacy Group',100,100);
        INSERT INTO group_members (id,group_id,tg_user_id,username,points,total_checkins,checkin_streak,message_count,joined_at,updated_at)
            VALUES ('old-member','old-group',42,'member',85,7,3,23,100,200);
        INSERT INTO points_ledger (id,group_id,tg_user_id,delta,balance_after,source,remark,created_at)
            VALUES ('old-ledger','old-group',42,-15,85,'mall','historical purchase',200);
        INSERT INTO red_packets (id,bot_id,group_id,tg_chat_id,creator_tg_id,total_points,remaining_points,total_count,remaining_count,expires_at,status,created_at)
            VALUES ('old-packet','old-bot','old-group',-1001,42,40,30,4,3,500,'active',200);
        INSERT INTO red_packet_claims (id,packet_id,tg_user_id,display_name,amount,created_at)
            VALUES ('old-claim','old-packet',43,'recipient',10,201);
        INSERT INTO scheduled_jobs (id,job_type,payload_json,run_at,status,created_at)
            VALUES ('old-job','red_packet_expire','{"packet_id":"old-packet"}',500,'pending',200);
        INSERT INTO mall_redemptions (id,item_id,item_title,group_id,tg_user_id,display_name,cost_points,redeem_code,status,created_at)
            VALUES ('old-order','old-item','Legacy Product','old-group',42,'member',15,'LEGACY-CODE','pending',200);
    "#).execute(&old).await.unwrap();
    let before_new_tables: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('mall_redemption_requests', 'points_message_events', 'points_transfers')")
        .fetch_one(&old).await.unwrap();
    assert_eq!(before_new_tables, 0);
    old.close().await;

    let url = format!("sqlite://{}", path.display());
    let migrated = SqliteStorage::connect(&url).await.unwrap();
    assert!(migrated.list_group_access_grants("old-owner").await.unwrap().is_empty(), "legacy ownership must not silently create grants");
    let member: (i64, i64, i64, i64) = sqlx::query_as("SELECT points,total_checkins,checkin_streak,message_count FROM group_members WHERE id='old-member'")
        .fetch_one(&migrated.pool).await.unwrap();
    assert_eq!(member, (85, 7, 3, 23));
    let ledger: (i64, i64, String, String) = sqlx::query_as(
        "SELECT delta,balance_after,source,remark FROM points_ledger WHERE id='old-ledger'",
    )
    .fetch_one(&migrated.pool)
    .await
    .unwrap();
    assert_eq!(
        ledger,
        (-15, 85, "mall".into(), "historical purchase".into())
    );
    let packet: (i64, i64, String) = sqlx::query_as(
        "SELECT remaining_points,remaining_count,status FROM red_packets WHERE id='old-packet'",
    )
    .fetch_one(&migrated.pool)
    .await
    .unwrap();
    assert_eq!(packet, (30, 3, "active".into()));
    let claim: (i64, i64) =
        sqlx::query_as("SELECT tg_user_id,amount FROM red_packet_claims WHERE id='old-claim'")
            .fetch_one(&migrated.pool)
            .await
            .unwrap();
    assert_eq!(claim, (43, 10));
    let job: (String, String, i64, String) = sqlx::query_as(
        "SELECT job_type,payload_json,run_at,status FROM scheduled_jobs WHERE id='old-job'",
    )
    .fetch_one(&migrated.pool)
    .await
    .unwrap();
    assert_eq!(
        job,
        (
            "red_packet_expire".into(),
            "{\"packet_id\":\"old-packet\"}".into(),
            500,
            "pending".into()
        )
    );
    let order: (String, String, i64, String) = sqlx::query_as("SELECT item_title,redeem_code,cost_points,status FROM mall_redemptions WHERE id='old-order'")
        .fetch_one(&migrated.pool).await.unwrap();
    assert_eq!(
        order,
        (
            "Legacy Product".into(),
            "LEGACY-CODE".into(),
            15,
            "pending".into()
        )
    );

    // Validate the new tables accept their intended records, not just that
    // names appeared in sqlite_master. The rows are disposable test fixtures.
    sqlx::raw_sql(r#"
        INSERT INTO mall_redemption_requests (request_key,item_id,tg_user_id,redemption_id,balance_after,is_cdkey,created_at)
            VALUES ('new-request','old-item',42,'old-order',85,0,300);
        INSERT INTO points_message_events (id,group_id,tg_user_id,created_at)
            VALUES ('message:old-group:123','old-group',42,300);
        INSERT INTO points_transfers (request_id,group_id,old_tg_user_id,new_tg_user_id,fee_percent,operator_id,operator_name,source_points,fee_points,transferred,new_balance,created_at)
            VALUES ('new-transfer','old-group',42,43,10,'operator','operator',10,1,9,9,300);
    "#).execute(&migrated.pool).await.unwrap();
    migrated.pool.close().await;
    drop(migrated);

    // SQLite starts the app by running all migrations again; check this is safe
    // and that the historical and newly added records both survive restart.
    let reopened = SqliteStorage::connect(&url).await.unwrap();
    let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT points FROM group_members WHERE id='old-member'), \
         (SELECT COUNT(*) FROM points_ledger WHERE id='old-ledger'), \
         (SELECT COUNT(*) FROM mall_redemption_requests WHERE request_key='new-request'), \
         (SELECT COUNT(*) FROM points_message_events WHERE id='message:old-group:123'), \
         (SELECT COUNT(*) FROM points_transfers WHERE request_id='new-transfer')",
    )
    .fetch_one(&reopened.pool)
    .await
    .unwrap();
    assert_eq!(counts, (85, 1, 1, 1, 1));
    reopened.pool.close().await;
    drop(reopened);
    let _ = std::fs::remove_file(path);
}
