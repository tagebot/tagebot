//! Exercises the exact D1 SQL against the project's shared SQLite/D1 schema.
//! D1's runtime bindings still require a separate Workers integration test.
#[path = "../../worker-cf/src/isolation_queries.rs"]
mod isolation_queries;

use sqlx::{sqlite::SqlitePoolOptions, Row, SqlitePool};

async fn fixture() -> SqlitePool {
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(teleops_core::INIT_SQL)
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(teleops_core::GROUP_ACCESS_GRANTS_SQL).execute(&db).await.unwrap();
    sqlx::raw_sql(
        r#"
        INSERT INTO users(id,username,password_hash,created_at,updated_at) VALUES
          ('a','alice','x',1,1), ('b','bob','x',1,1);
        INSERT INTO bots(id,owner_user_id,name,token_encrypted,webhook_secret,is_active,created_at,updated_at) VALUES
          ('a1','a','A1','x','x',1,1,1), ('a2','a','A2','x','x',0,1,1),
          ('b1','b','B1','x','x',1,1,1);
        INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES
          ('ga','a1',100,1,1), ('ga2','a2',101,1,1), ('gb','b1',200,1,1);
        INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES
          ('ga','a','root',1), ('ga2','a','root',1), ('gb','b','root',1);
        INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES
          ('ma','ga',10,11,1,1), ('ma2','ga2',11,7,1,1), ('mb','gb',20,90,1,1);
        INSERT INTO lotteries(id,bot_id,group_id,tg_chat_id,title,prize,status,created_at) VALUES
          ('la','a1','ga',100,'a','p','active',1), ('lb','b1','gb',200,'b','p','active',1),
          ('ld','a1','ga',100,'d','p','drawn',1);
        INSERT INTO pending_verifications(id,bot_id,group_id,tg_chat_id,tg_user_id,expected_answer,expires_at,status,created_at) VALUES
          ('va','a1','ga',100,10,'x',1,'pending',1), ('vb','b1','gb',200,20,'x',1,'pending',1),
          ('vd','a1','ga',100,11,'x',1,'passed',1);
        INSERT INTO broadcast_tasks(id,bot_id,created_by,content,target_group_ids_json,created_at) VALUES
          ('ba1','a1','alice','A-old','["ga"]',1), ('ba2','a2','alice','A-new','["ga2"]',3), ('bb','b1','bob','B-secret','["gb"]',2);
        "#,
    ).execute(&db).await.unwrap();
    db
}

async fn broadcast_ids(db: &SqlitePool, owner: &str, limit: i64) -> Vec<String> {
    sqlx::query(isolation_queries::BROADCASTS_BY_OWNER)
        .bind(owner)
        .bind(limit)
        .fetch_all(db)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get("id"))
        .collect()
}

#[tokio::test]
async fn broadcasts_are_scoped_before_sorting_and_limit() {
    let db = fixture().await;
    assert_eq!(broadcast_ids(&db, "a", 10).await, ["ba2", "ba1"]);
    assert_eq!(broadcast_ids(&db, "b", 10).await, ["bb"]);
    assert_eq!(broadcast_ids(&db, "a", 1).await, ["ba2"]);
    assert!(broadcast_ids(&db, "missing", 10).await.is_empty());
    assert!(broadcast_ids(&db, "a' OR 1=1 --", 10).await.is_empty());
    let all = sqlx::query(isolation_queries::BROADCASTS_ALL)
        .bind(10)
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(all.len(), 3);
}

#[tokio::test]
async fn shared_bot_broadcast_requires_access_to_every_target() {
    let db = fixture().await;
    sqlx::raw_sql(r#"
      INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES('ga3','a1',102,1,1);
      INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES('ga3','b','root',1);
      INSERT INTO broadcast_tasks(id,bot_id,created_by,content,target_group_ids_json,created_at) VALUES
        ('shared','a1','alice','secret','["ga","ga3"]',5);
    "#).execute(&db).await.unwrap();
    assert!(!broadcast_ids(&db,"a",10).await.contains(&"shared".into()));
    assert!(!broadcast_ids(&db,"b",10).await.contains(&"shared".into()));
    sqlx::query("INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES('ga3','a','root',1)").execute(&db).await.unwrap();
    assert!(broadcast_ids(&db,"a",10).await.contains(&"shared".into()));
    sqlx::query("DELETE FROM group_access_grants WHERE group_id='ga' AND user_id='a'").execute(&db).await.unwrap();
    assert!(!broadcast_ids(&db,"a",10).await.contains(&"shared".into()));
}

#[tokio::test]
async fn explicit_bot_and_group_filters_do_not_override_tenant_scope() {
    let db = fixture().await;
    for (bot, owner, expected) in [
        ("a1", "a", 1),
        ("a1", "b", 0),
        ("b1", "a", 0),
        ("b1", "b", 1),
    ] {
        let rows = sqlx::query(isolation_queries::GROUPS_BY_BOT_AND_OWNER)
            .bind(bot)
            .bind(owner)
            .fetch_all(&db)
            .await
            .unwrap();
        assert_eq!(rows.len(), expected, "bot={bot}, owner={owner}");
    }
    for (group, owner, expected) in [
        ("ga", "a", 2),
        ("ga", "b", 0),
        ("gb", "a", 0),
        ("gb", "b", 1),
    ] {
        let rows = sqlx::query(isolation_queries::LOTTERIES_BY_GROUP_AND_OWNER)
            .bind(group)
            .bind(owner)
            .fetch_all(&db)
            .await
            .unwrap();
        assert_eq!(rows.len(), expected, "group={group}, owner={owner}");
    }
}

fn counts(row: &sqlx::sqlite::SqliteRow) -> [i64; 8] {
    [
        "total_bots",
        "active_bots",
        "total_groups",
        "total_members",
        "total_points_issued",
        "active_lotteries",
        "pending_verifications",
        "total_users",
    ]
    .map(|name| row.get(name))
}

#[tokio::test]
async fn dashboard_counts_exclude_other_tenants_and_keep_admin_totals() {
    let db = fixture().await;
    let tenant_a = sqlx::query(isolation_queries::DASHBOARD_BY_OWNER)
        .bind("a")
        .fetch_one(&db)
        .await
        .unwrap();
    let tenant_b = sqlx::query(isolation_queries::DASHBOARD_BY_OWNER)
        .bind("b")
        .fetch_one(&db)
        .await
        .unwrap();
    let unknown = sqlx::query(isolation_queries::DASHBOARD_BY_OWNER)
        .bind("missing")
        .fetch_one(&db)
        .await
        .unwrap();
    let global = sqlx::query(isolation_queries::DASHBOARD_ALL)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(counts(&tenant_a), [2, 1, 2, 2, 18, 1, 1, 0]);
    assert_eq!(counts(&tenant_b), [1, 1, 1, 1, 90, 1, 1, 0]);
    assert_eq!(counts(&unknown), [0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(counts(&global), [3, 2, 3, 3, 108, 2, 2, 2]);
}

#[tokio::test]
async fn deleting_bot_hides_its_groups_and_stats_but_keeps_history() {
    let db = fixture().await;
    sqlx::query("DELETE FROM bots WHERE id='a1'").execute(&db).await.unwrap();
    assert!(sqlx::query(isolation_queries::GROUPS_BY_BOT).bind("a1").fetch_all(&db).await.unwrap().is_empty());
    let groups = sqlx::query(isolation_queries::GROUPS_ALL).fetch_all(&db).await.unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(counts(&sqlx::query(isolation_queries::DASHBOARD_ALL).fetch_one(&db).await.unwrap()), [2,1,2,2,97,1,1,2]);
    let points: i64 = sqlx::query_scalar("SELECT points FROM group_members WHERE id='ma'").fetch_one(&db).await.unwrap();
    assert_eq!(points,11);
}
