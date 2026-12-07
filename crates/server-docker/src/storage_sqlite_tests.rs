use super::*;

#[tokio::test]
async fn ledger_enriches_current_member_without_losing_or_crossing_groups() {
    let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO group_members(id,group_id,tg_user_id,username,first_name,last_name,joined_at,updated_at) VALUES
          ('m1','g1',10,'alice','Alice','One',1,1),
          ('m2','g2',10,'other','Other','Group',1,1),
          ('m3','g2',11,'secret','Wrong','Group',1,1);
        INSERT INTO points_ledger(id,group_id,tg_user_id,delta,balance_after,source,created_at) VALUES
          ('a','g1',10,5,5,'checkin',2), ('b','g1',11,3,3,'test',1);
    "#).execute(&db).await.unwrap();
    let repo = SqliteStorage { pool: db };
    let rows = repo.list_points_ledger("g1", None, 10).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((&rows[0].username[..], &rows[0].first_name[..], &rows[0].last_name[..]), ("alice", "Alice", "One"));
    assert_eq!((&rows[1].username[..], &rows[1].first_name[..], &rows[1].last_name[..]), ("", "", ""));
    let filtered = repo.list_points_ledger("g1", Some(10), 10).await.unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].username, "alice");
}

#[tokio::test]
async fn deleted_bot_groups_are_hidden_but_history_is_preserved() {
    let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO bots(id,owner_user_id,name,token_encrypted,webhook_secret,created_at,updated_at) VALUES
          ('old','owner','old','x','x',1,1), ('other','owner','other','x','x',1,1);
        INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES
          ('old-group','old',-10,1,1), ('other-group','other',-11,1,1);
        INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES ('other-group','owner','root',1);
        INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES
          ('old-member','old-group',20,123,1,1), ('other-member','other-group',21,4,1,1);
        INSERT INTO points_ledger(id,group_id,tg_user_id,delta,balance_after,source,created_at)
          VALUES ('old-ledger','old-group',20,123,123,'test',1);
        INSERT INTO lotteries(id,bot_id,group_id,tg_chat_id,title,prize,status,created_at)
          VALUES ('old-lottery','old','old-group',-10,'test','test','active',1);
        INSERT INTO pending_verifications(id,bot_id,group_id,tg_chat_id,tg_user_id,expected_answer,expires_at,status,created_at)
          VALUES ('old-verification','old','old-group',-10,20,'x',10,'pending',1);
    "#).execute(&db).await.unwrap();
    let repo = SqliteStorage { pool: db };
    repo.delete_bot("old").await.unwrap();
    assert!(repo.list_groups(Some("old"), None).await.unwrap().is_empty());
    assert_eq!(repo.list_groups(None, None).await.unwrap().iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), vec!["other-group"]);
    assert_eq!(repo.list_groups(None, Some("owner")).await.unwrap().len(),1);
    let stats = repo.get_dashboard_stats(None).await.unwrap();
    assert_eq!((stats.total_groups, stats.total_members, stats.total_points_issued, stats.active_lotteries, stats.pending_verifications), (1,1,4,0,0));
    let retained: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger WHERE id='old-ledger'").fetch_one(&repo.pool).await.unwrap();
    assert_eq!(retained, 1);
    assert_eq!(repo.get_member("old-group",20).await.unwrap().unwrap().points,123);
}

#[tokio::test]
async fn migration_preserves_group_data_is_idempotent_and_refuses_collisions() {
    let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO groups(id,bot_id,tg_chat_id,title,chat_type,settings_json,created_at,updated_at) VALUES
        ('g1','bot-a',-100,'old','group','{"block_links":true}',1,1),
        ('g2','bot-a',-200,'conflict','group','{}',1,1),
        ('g3','bot-b',-100,'other bot','group','{}',1,1);
        INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at)
        VALUES ('member','g1',123,99,1,1);
        INSERT INTO lotteries(id,bot_id,group_id,tg_chat_id,title,prize,created_at)
        VALUES ('lot','bot-a','g1',-100,'t','p',1);
    "#).execute(&db).await.unwrap();
    let repo = SqliteStorage { pool: db };
    assert!(matches!(repo.migrate_group_chat("bot-a", -100, -200, 2).await, Err(AppError::Conflict(_))));
    assert!(repo.migrate_group_chat("bot-a", -100, -1000000012345, 3).await.unwrap());
    assert!(!repo.migrate_group_chat("bot-a", -100, -1000000012345, 4).await.unwrap());
    assert!(repo.migrate_group_chat("bot-a", -100, 3, 4).await.is_err());
    let migrated = repo.get_group_by_chat("bot-a", -1000000012345).await.unwrap().unwrap();
    assert_eq!((migrated.id.as_str(), migrated.chat_type.as_str()), ("g1", "supergroup"));
    assert!(migrated.settings.block_links);
    assert_eq!(repo.get_member("g1", 123).await.unwrap().unwrap().points, 99);
    assert_eq!(repo.get_group_by_chat("bot-b", -100).await.unwrap().unwrap().id, "g3");
    let original_chat: i64 = sqlx::query_scalar("SELECT tg_chat_id FROM lotteries WHERE id='lot'")
        .fetch_one(&repo.pool).await.unwrap();
    assert_eq!(original_chat, -100);
}

#[tokio::test]
async fn stale_mall_edit_cannot_restore_sold_stock_and_can_retry() {
    let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(ENHANCEMENTS_SQL).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO mall_items(id,group_id,title,cost_points,stock,created_at,updated_at) VALUES('i','g','old',10,1,1,1)")
        .execute(&db).await.unwrap();
    let repo = SqliteStorage { pool: db };
    let snapshot = repo.get_mall_item("i").await.unwrap().unwrap();
    let mut edited = snapshot.clone(); edited.title = "new".into();
    // Model a checkout committing after the editor loaded the item. Keep the
    // same updated_at second to prove the comparison does not rely on a clock.
    sqlx::query("UPDATE mall_items SET stock=0 WHERE id='i'").execute(&repo.pool).await.unwrap();
    assert!(matches!(repo.update_mall_item(&edited, &snapshot).await, Err(AppError::Conflict(_))));
    let current = repo.get_mall_item("i").await.unwrap().unwrap();
    assert_eq!(current.stock, 0);
    assert_eq!(current.title, "old");
    let mut retry = current.clone(); retry.title = "new".into();
    repo.update_mall_item(&retry, &current).await.unwrap();
    let saved = repo.get_mall_item("i").await.unwrap().unwrap();
    assert_eq!((saved.stock, saved.title.as_str()), (0, "new"));
}

#[tokio::test]
async fn explicit_resource_filter_cannot_override_owner_scope() {
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(ENHANCEMENTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(
        r#"
        INSERT INTO bots(id,owner_user_id,name,token_encrypted,webhook_secret,created_at,updated_at) VALUES
          ('a1','a','A','x','x',1,1), ('b1','b','B','x','x',1,1);
        INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES
          ('ga','a1',100,1,1), ('gb','b1',200,1,1);
        INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES ('ga','a','root',1),('gb','b','root',1);
        INSERT INTO lotteries(id,bot_id,group_id,tg_chat_id,title,prize,created_at) VALUES
          ('la','a1','ga',100,'a','p',1), ('lb','b1','gb',200,'b','p',1);
        "#,
    ).execute(&db).await.unwrap();
    let repo = SqliteStorage { pool: db };

    assert_eq!(
        repo.list_groups(Some("a1"), Some("a")).await.unwrap().len(),
        1
    );
    assert!(repo
        .list_groups(Some("a1"), Some("b"))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(repo.list_groups(Some("a1"), None).await.unwrap().len(), 1);
    assert_eq!(repo.list_groups(None, Some("a")).await.unwrap().len(), 1);
    assert_eq!(repo.list_groups(None, None).await.unwrap().len(), 2);
    assert_eq!(
        repo.list_lotteries(Some("ga"), Some("a"))
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(repo
        .list_lotteries(Some("ga"), Some("b"))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        repo.list_lotteries(Some("ga"), None).await.unwrap().len(),
        1
    );
    assert_eq!(repo.list_lotteries(None, Some("a")).await.unwrap().len(), 1);
    assert_eq!(repo.list_lotteries(None, None).await.unwrap().len(), 2);
}

#[tokio::test]
async fn retry_does_not_reopen_a_completed_refund_job() {
    let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    let repo = SqliteStorage { pool: db };
    repo.enqueue_job(&ScheduledJob {
        id: "refund".into(), job_type: "red_packet_expire".into(), payload_json: "{}".into(),
        run_at: 10, status: "pending".into(), last_error: None, created_at: 1,
    }).await.unwrap();
    repo.retry_job("refund", 100, "transient").await.unwrap();
    assert!(repo.list_due_jobs(99, 10).await.unwrap().is_empty());
    assert_eq!(repo.list_due_jobs(100, 10).await.unwrap().len(), 1);
    repo.mark_job_done("refund").await.unwrap();
    repo.retry_job("refund", 200, "late failure").await.unwrap();
    assert!(repo.list_due_jobs(300, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn bot_group_settings_are_scoped_and_preserve_other_fields() {
    let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::raw_sql(INIT_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO groups(id,bot_id,tg_chat_id,settings_json,is_active,created_at,updated_at) VALUES
        ('g1','bot-a',-1001,'{"block_links":false,"checkin_enabled":true,"welcome_text":"keep"}',1,1,1),
        ('g2','bot-a',-1002,'{}',0,1,1), ('g3','bot-b',-1003,'{}',1,1,1);
    "#).execute(&db).await.unwrap();
    let repo = SqliteStorage { pool: db };
    assert!(!repo.set_group_bool_setting("bot-b", "g1", "block_links", true).await.unwrap());
    assert!(repo.set_group_bool_setting("bot-a", "g1", "block_links", true).await.unwrap());
    assert!(repo.set_group_bool_setting("bot-a", "g1", "checkin_enabled", false).await.unwrap());
    assert!(repo.set_group_bool_setting("bot-a", "g1", "unknown", true).await.is_err());
    let json: String = sqlx::query_scalar("SELECT settings_json FROM groups WHERE id='g1'")
        .fetch_one(&repo.pool).await.unwrap();
    let settings: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(settings["block_links"], true);
    assert_eq!(settings["checkin_enabled"], false);
    assert_eq!(settings["welcome_text"], "keep");
    let groups = repo.list_bot_groups_page("bot-a", 0, 9).await.unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, "g1");
}
