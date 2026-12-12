//! Run only against a dedicated disposable PostgreSQL database:
//! TAGEBOT_TEST_POSTGRES_URL=postgres://... cargo test postgres_tests -- --ignored
use super::*;
use std::sync::Arc;
use tokio::task::JoinSet;

fn test_postgres_url() -> String {
    std::env::var("TAGEBOT_TEST_POSTGRES_URL")
        .or_else(|_| std::env::var("TELEOPS_TEST_POSTGRES_URL"))
        .expect("TAGEBOT_TEST_POSTGRES_URL must point to a disposable test database")
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn curfew_and_level_whitelist_are_scoped_and_curfew_claims_are_exclusive() {
    let (repo,prefix)=fixture().await;
    let group=format!("{prefix}-group");let bot=format!("{prefix}-bot");
    let chat=-((Uuid::new_v4().as_u128() % 1_000_000_000_000_u128) as i64)-1;
    repo.set_level_permission_whitelist(&group,77,true,1).await.unwrap();
    assert!(repo.has_level_permission_whitelist(&group,77).await.unwrap());
    assert!(!repo.has_level_permission_whitelist("unrelated",77).await.unwrap());
    assert!(repo.claim_curfew(&group,&bot,chat,"first",100).await.unwrap());
    assert!(!repo.claim_curfew("other","bot2",chat,"second",100).await.unwrap());
    let mut state=repo.get_curfew_state(chat).await.unwrap().unwrap();state.phase="on".into();repo.save_curfew_state(&state).await.unwrap();
    repo.release_curfew(chat,"first").await.unwrap();
    assert!(!repo.claim_curfew("other","bot2",chat,"second",101).await.unwrap());
    assert!(repo.claim_curfew(&group,&bot,chat,"third",101).await.unwrap());
    let mut state=repo.get_curfew_state(chat).await.unwrap().unwrap();state.phase="off".into();repo.save_curfew_state(&state).await.unwrap();repo.release_curfew(chat,"third").await.unwrap();
    assert!(repo.claim_curfew("other","bot2",chat,"fourth",102).await.unwrap());
    repo.set_level_permission_whitelist(&group,77,false,1).await.unwrap();
    assert!(!repo.has_level_permission_whitelist(&group,77).await.unwrap());
    sqlx::query("DELETE FROM group_curfew_state WHERE tg_chat_id=$1").bind(chat).execute(&repo.pool).await.unwrap();
}

async fn fixture() -> (Arc<PostgresStorage>, String) {
    let url = test_postgres_url();
    (
        Arc::new(PostgresStorage::connect(&url).await.unwrap()),
        Uuid::new_v4().to_string(),
    )
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn postgres_anonymous_command_claim_is_exclusive() {
    let (repo,prefix)=fixture().await;
    let id=format!("{prefix}-anonymous-claim");
    let mut tasks=JoinSet::new();
    for _ in 0..12 {let repo=repo.clone();let id=id.clone();tasks.spawn(async move {repo.claim_anonymous_admin_command(&id,1).await.unwrap()});}
    let mut won=0;
    while let Some(result)=tasks.join_next().await {if result.unwrap(){won+=1;}}
    assert_eq!(won,1);
    sqlx::query("DELETE FROM scheduled_jobs WHERE id=$1").bind(&id).execute(&repo.pool).await.unwrap();
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn shared_bot_group_grants_scope_lists_broadcasts_and_statistics() {
    let (repo, prefix) = fixture().await;
    let bot = format!("{prefix}-bot");
    let a = format!("{prefix}-group-a");
    let b = format!("{prefix}-group-b");
    let user = format!("{prefix}-user");
    sqlx::query("INSERT INTO bots(id,owner_user_id,name,token_encrypted,webhook_secret,created_at,updated_at) VALUES($1,'root','Bot','x','x',1,1)").bind(&bot).execute(&repo.pool).await.unwrap();
    for (id,chat) in [(&a,-6001_i64),(&b,-6002_i64)] {
        sqlx::query("INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES($1,$2,$3,1,1)").bind(id).bind(&bot).bind(chat).execute(&repo.pool).await.unwrap();
    }
    let grant = |group_id: &str| GroupAccessGrant { group_id:group_id.into(),user_id:user.clone(),granted_by:"root".into(),created_at:1 };
    repo.grant_group_access(&grant(&a)).await.unwrap();
    let make_task = |id: &str, targets: Vec<String>| BroadcastTask { id:format!("{prefix}-{id}"),bot_id:bot.clone(),created_by:"root".into(),content:"test".into(),parse_mode:"HTML".into(),target_group_ids:targets,topic_id:None,status:"sent".into(),sent_count:1,failed_count:0,created_at:1 };
    repo.create_broadcast(&make_task("one",vec![a.clone()])).await.unwrap();
    repo.create_broadcast(&make_task("both",vec![a.clone(),b.clone()])).await.unwrap();
    assert_eq!(repo.list_groups(Some(&bot),Some(&user)).await.unwrap().len(),1);
    assert_eq!(repo.list_broadcasts(Some(&user),10).await.unwrap().len(),1);
    assert_eq!(repo.get_dashboard_stats(Some(&user)).await.unwrap().total_groups,1);
    repo.grant_group_access(&grant(&b)).await.unwrap();
    assert_eq!(repo.list_broadcasts(Some(&user),10).await.unwrap().len(),2);
    repo.revoke_group_access(&user,&a).await.unwrap();
    assert!(repo.list_broadcasts(Some(&user),10).await.unwrap().is_empty());
    assert_eq!(repo.get_dashboard_stats(Some(&user)).await.unwrap().total_groups,1);
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn level_tag_jobs_restore_one_cursor_and_page_by_stable_member_id() {
    let (repo, prefix) = fixture().await;
    let group = format!("{prefix}-levels");
    let other = format!("{prefix}-other");
    for (scope, uid, points) in [(&group, 9_i64, 1_i64), (&group, 3, 100), (&group, 9007199254740000, 0), (&other, 4, 99)] {
        sqlx::query("INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES ($1,$2,$3,$4,1,1)")
            .bind(format!("{prefix}-{scope}-{uid}")).bind(scope).bind(uid).bind(points)
            .execute(&repo.pool).await.unwrap();
    }
    assert_eq!(repo.level_sync_member_ids(&group,0,2).await.unwrap(),vec![3,9]);
    sqlx::query("UPDATE group_members SET points=9999 WHERE group_id=$1 AND tg_user_id=9")
        .bind(&group).execute(&repo.pool).await.unwrap();
    assert_eq!(repo.level_sync_member_ids(&group,9,2).await.unwrap(),vec![9007199254740000]);
    assert!(repo.level_sync_member_ids(&group,9007199254740000,2).await.unwrap().is_empty());
    repo.save_level_sync_job(&group,0,-10,None).await.unwrap();
    repo.save_level_sync_job(&group,9,-10,Some("retry pending")).await.unwrap();
    let id=format!("level-tags:{group}");
    let jobs=repo.due_level_sync_jobs(-9).await.unwrap();
    assert_eq!(jobs.len(),1);
    assert_eq!(jobs[0].id,id);
    assert_eq!(jobs[0].last_error.as_deref(),Some("retry pending"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&jobs[0].payload_json).unwrap()["after_user_id"],9);
    assert!(repo.list_due_jobs(i64::MAX,1000).await.unwrap().iter().all(|job|job.job_type!="level_tag_sync"));
    assert!(repo.due_level_sync_jobs(-11).await.unwrap().is_empty());
    repo.mark_job_done(&id).await.unwrap();
    assert!(repo.due_level_sync_jobs(-9).await.unwrap().is_empty());
    repo.save_level_sync_job(&group,0,-10,None).await.unwrap();
    let jobs=repo.due_level_sync_jobs(-9).await.unwrap();
    assert_eq!(jobs.len(),1);
    assert_eq!(jobs[0].status,"pending");
    assert!(jobs[0].last_error.is_none());
    let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM scheduled_jobs WHERE id=$1")
        .bind(&id).fetch_one(&repo.pool).await.unwrap();
    assert_eq!(count,1);
    sqlx::query("DELETE FROM scheduled_jobs WHERE id=$1").bind(&id).execute(&repo.pool).await.unwrap();
    sqlx::query("DELETE FROM group_members WHERE group_id=$1 OR group_id=$2")
        .bind(&group).bind(&other).execute(&repo.pool).await.unwrap();
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn chat_charge_is_idempotent_and_never_overdraws() {
    let (repo, prefix) = fixture().await;
    let group = format!("{prefix}-group");
    let make = |id:String, delta:i64| PointsLedger { id, group_id:group.clone(), tg_user_id:42,
        delta, balance_after:0, source:"chat_cost".into(), remark:"发言积分消耗".into(), created_at:1 };
    repo.atomic_adjust_points(&make(format!("{prefix}-seed"),10)).await.unwrap();
    let charge = make(format!("chat-cost:{group}:55"),-6);
    let mut tasks = JoinSet::new();
    for _ in 0..12 { let repo=repo.clone(); let charge=charge.clone();
        tasks.spawn(async move { repo.atomic_charge_message(&charge).await }); }
    while let Some(result) = tasks.join_next().await { assert_eq!(result.unwrap().unwrap(),Some(4)); }
    assert_eq!(repo.get_member(&group,42).await.unwrap().unwrap().points,4);
    let reward = make(format!("message:{group}:55"),1);
    repo.atomic_award_message_points(&reward,"2026-12-06",0,10).await.unwrap();
    assert_eq!(repo.atomic_charge_message(&charge).await.unwrap(),Some(5));
    let denied=make(format!("chat-cost:{group}:56"),-6);
    assert_eq!(repo.atomic_charge_message(&denied).await.unwrap(),None);
    repo.atomic_adjust_points(&make(format!("{prefix}-topup"),10)).await.unwrap();
    assert_eq!(repo.atomic_charge_message(&denied).await.unwrap(),None);
    assert_eq!(repo.get_member(&group,42).await.unwrap().unwrap().points,15);

    // Competing distinct messages cannot spend the same balance twice.
    let a=make(format!("chat-cost:{group}:57"),-10);
    let b=make(format!("chat-cost:{group}:58"),-10);
    let (a,b)=tokio::join!(repo.atomic_charge_message(&a),repo.atomic_charge_message(&b));
    assert_eq!([a.unwrap().is_some(),b.unwrap().is_some()].into_iter().filter(|x|*x).count(),1);
    assert_eq!(repo.get_member(&group,42).await.unwrap().unwrap().points,5);
    sqlx::query("DELETE FROM points_ledger WHERE group_id = $1").bind(&group).execute(&repo.pool).await.unwrap();
    sqlx::query("DELETE FROM points_message_events WHERE group_id = $1").bind(&group).execute(&repo.pool).await.unwrap();
    sqlx::query("DELETE FROM group_members WHERE group_id = $1").bind(&group).execute(&repo.pool).await.unwrap();
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn ledger_enriches_member_and_retains_unmatched_rows() {
    let (repo, prefix) = fixture().await;
    let group = format!("{prefix}-group");
    let other_group = format!("{prefix}-other");
    sqlx::query("INSERT INTO group_members(id,group_id,tg_user_id,username,first_name,last_name,joined_at,updated_at) VALUES ($1,$2,10,'alice','Alice','One',1,1), ($3,$4,11,'secret','Other','Group',1,1)")
        .bind(format!("{prefix}-m1")).bind(&group).bind(format!("{prefix}-m2")).bind(&other_group)
        .execute(&repo.pool).await.unwrap();
    sqlx::query("INSERT INTO points_ledger(id,group_id,tg_user_id,delta,balance_after,source,created_at) VALUES ($1,$2,10,5,5,'checkin',2), ($3,$2,11,3,3,'test',1)")
        .bind(format!("{prefix}-l1")).bind(&group).bind(format!("{prefix}-l2"))
        .execute(&repo.pool).await.unwrap();
    let rows = repo.list_points_ledger(&group, None, 10).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((&rows[0].username[..], &rows[0].first_name[..], &rows[0].last_name[..]), ("alice", "Alice", "One"));
    assert_eq!((&rows[1].username[..], &rows[1].first_name[..], &rows[1].last_name[..]), ("", "", ""));
    assert_eq!(repo.list_points_ledger(&group, Some(10), 10).await.unwrap()[0].username, "alice");
    sqlx::query("DELETE FROM points_ledger WHERE group_id = $1").bind(&group).execute(&repo.pool).await.unwrap();
    sqlx::query("DELETE FROM group_members WHERE group_id = $1 OR group_id = $2").bind(&group).bind(&other_group).execute(&repo.pool).await.unwrap();
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn deleted_bot_is_excluded_from_global_groups_and_dashboard() {
    let url = test_postgres_url();
    let admin = PgPoolOptions::new().max_connections(1).connect(&url).await.unwrap();
    // Isolate global counts from the other tests running in parallel.
    let schema = format!("tagebot_delete_test_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE SCHEMA \"{schema}\"")).execute(&admin).await.unwrap();
    let selected_schema = schema.clone();
    let pool = PgPoolOptions::new().max_connections(3).after_connect(move |conn, _| {
        let query = format!("SET search_path TO \"{selected_schema}\"");
        Box::pin(async move { sqlx::query(&query).execute(conn).await?; Ok(()) })
    }).connect(&url).await.unwrap();
    crate::postgres_migrations::migrate(&pool).await.unwrap();
    sqlx::raw_sql(r#"
        INSERT INTO bots(id,owner_user_id,name,token_encrypted,webhook_secret,created_at,updated_at) VALUES
          ('old','owner','old','x','x',1,1), ('other','owner','other','x','x',1,1);
        INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES
          ('old-group','old',-10,1,1), ('other-group','other',-11,1,1);
        INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES
          ('old-member','old-group',20,123,1,1), ('other-member','other-group',21,4,1,1);
        INSERT INTO points_ledger(id,group_id,tg_user_id,delta,balance_after,source,created_at)
          VALUES ('old-ledger','old-group',20,123,123,'test',1);
        INSERT INTO lotteries(id,bot_id,group_id,tg_chat_id,title,prize,status,created_at)
          VALUES ('old-lottery','old','old-group',-10,'test','test','active',1);
        INSERT INTO pending_verifications(id,bot_id,group_id,tg_chat_id,tg_user_id,expected_answer,expires_at,status,created_at)
          VALUES ('old-verification','old','old-group',-10,20,'x',10,'pending',1);
    "#).execute(&pool).await.unwrap();
    let repo = PostgresStorage { pool };
    repo.delete_bot("old").await.unwrap();
    assert!(repo.list_groups(Some("old"), None).await.unwrap().is_empty());
    assert_eq!(repo.list_groups(None,None).await.unwrap().iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),vec!["other-group"]);
    let stats = repo.get_dashboard_stats(None).await.unwrap();
    assert_eq!((stats.total_groups,stats.total_members,stats.total_points_issued,stats.active_lotteries,stats.pending_verifications),(1,1,4,0,0));
    assert_eq!(repo.get_member("old-group",20).await.unwrap().unwrap().points,123);
    let ledger: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger WHERE id='old-ledger'").fetch_one(&repo.pool).await.unwrap();
    assert_eq!(ledger,1);
    repo.pool.close().await;
    sqlx::query(&format!("DROP SCHEMA \"{schema}\" CASCADE")).execute(&admin).await.unwrap();
    admin.close().await;
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn entities_settings_scope_and_bigint_ids() {
    let (repo, prefix) = fixture().await;
    let user = User {
        id: format!("{prefix}-user"),
        username: format!("{prefix}-username"),
        password_hash: "test".into(),
        role: "tenant_admin".into(),
        totp_secret: None,
        totp_enabled: false,
        telegram_id: Some(6_000_000_001),
        is_active: true,
        created_at: 1,
        updated_at: 1,
    };
    repo.create_user(&user).await.unwrap();
    assert_eq!(
        repo.get_user_by_username(&user.username)
            .await
            .unwrap()
            .unwrap()
            .telegram_id,
        user.telegram_id
    );
    let bot = BotRecord {
        id: format!("{prefix}-bot"),
        owner_user_id: user.id.clone(),
        name: "test bot".into(),
        username: "test_bot".into(),
        tg_bot_id: 6_000_000_002,
        token_encrypted: "fixture".into(),
        webhook_secret: "fixture".into(),
        webhook_url: String::new(),
        mode: "polling".into(),
        is_active: true,
        last_error: None,
        created_at: 1,
        updated_at: 1,
    };
    repo.create_bot(&bot).await.unwrap();
    assert_eq!(
        repo.get_bot(&bot.id).await.unwrap().unwrap().tg_bot_id,
        bot.tg_bot_id
    );
    assert!(!repo.set_bot_identity_if_unchanged(&bot.id, "wrong-token", bot.tg_bot_id, bot.tg_bot_id, "changed_bot", 2).await.unwrap());
    assert!(repo.set_bot_identity_if_unchanged(&bot.id, "fixture", bot.tg_bot_id, bot.tg_bot_id, "changed_bot", 2).await.unwrap());
    assert_eq!(repo.get_bot(&bot.id).await.unwrap().unwrap().username, "changed_bot");
    let group = GroupRecord {
        id: format!("{prefix}-group"),
        bot_id: bot.id.clone(),
        tg_chat_id: -6_000_000_003,
        title: "group".into(),
        chat_type: "supergroup".into(),
        is_forum: false,
        is_active: true,
        settings: GroupSettings::default(),
        created_at: 1,
        updated_at: 1,
    };
    repo.upsert_group(&group).await.unwrap();
    repo.grant_group_access(&GroupAccessGrant { group_id:group.id.clone(),user_id:user.id.clone(),granted_by:"fixture".into(),created_at:1 }).await.unwrap();
    assert_eq!(
        repo.get_group_by_chat(&bot.id, group.tg_chat_id)
            .await
            .unwrap()
            .unwrap()
            .id,
        group.id
    );
    assert!(repo
        .list_groups(Some(&bot.id), Some("other-owner"))
        .await
        .unwrap()
        .is_empty());
    assert!(!repo
        .set_group_bool_setting("wrong-bot", &group.id, "block_links", true)
        .await
        .unwrap());
    assert!(repo
        .set_group_bool_setting(&bot.id, &group.id, "block_links", true)
        .await
        .unwrap());
    assert!(
        repo.get_group(&group.id)
            .await
            .unwrap()
            .unwrap()
            .settings
            .block_links
    );
    assert_eq!(
        repo.list_bot_groups_page(&bot.id, 0, 10)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(!repo.set_group_removed(&bot.id,&group.id,true).await.unwrap());
    repo.set_group_membership(&bot.id,group.tg_chat_id,false).await.unwrap();
    assert!(repo.set_group_removed(&bot.id,&group.id,true).await.unwrap());
    repo.set_group_membership(&bot.id,group.tg_chat_id,true).await.unwrap();
    assert!(!repo.set_group_bool_setting(&bot.id,&group.id,"block_links",false).await.unwrap());
    assert!(repo.list_bot_groups_page(&bot.id,0,10).await.unwrap().is_empty());
    assert!(repo.set_group_removed(&bot.id,&group.id,false).await.unwrap());
    assert!(repo.get_group(&group.id).await.unwrap().unwrap().settings.block_links);
    let mut conflict = group.clone();
    conflict.id = format!("{prefix}-conflict");
    conflict.tg_chat_id = -6_000_000_004;
    repo.upsert_group(&conflict).await.unwrap();
    assert!(matches!(repo.migrate_group_chat(&bot.id, group.tg_chat_id, conflict.tg_chat_id, 2).await, Err(AppError::Conflict(_))));
    let destination = -1_000_000_123_456_i64;
    assert!(repo.migrate_group_chat(&bot.id, group.tg_chat_id, destination, 3).await.unwrap());
    assert!(!repo.migrate_group_chat(&bot.id, group.tg_chat_id, destination, 4).await.unwrap());
    let saved = repo.get_group_by_chat(&bot.id, destination).await.unwrap().unwrap();
    assert_eq!(saved.id, group.id);
    assert_eq!(saved.chat_type, "supergroup");
    assert!(saved.settings.block_links);
    let member_id = format!("{prefix}-member");
    sqlx::query("INSERT INTO group_members(id,group_id,tg_user_id,points,joined_at,updated_at) VALUES($1,$2,42,123,1,1)")
        .bind(&member_id).bind(&group.id).execute(&repo.pool).await.unwrap();
    assert_eq!(repo.get_dashboard_stats(Some(&user.id)).await.unwrap().total_points_issued,123);
    repo.delete_bot(&bot.id).await.unwrap();
    assert!(repo.get_bot(&bot.id).await.unwrap().is_none());
    assert!(repo.list_groups(Some(&bot.id),None).await.unwrap().is_empty());
    assert!(!repo.list_groups(None,None).await.unwrap().iter().any(|g| g.id == group.id));
    let stats = repo.get_dashboard_stats(Some(&user.id)).await.unwrap();
    assert_eq!((stats.total_groups,stats.total_members,stats.total_points_issued),(0,0,0));
    assert_eq!(repo.get_member(&group.id,42).await.unwrap().unwrap().points,123);
    repo.delete_user(&user.id).await.unwrap();
    assert!(repo.get_user_by_id(&user.id).await.unwrap().is_none());
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn concurrent_points_checkins_and_message_rewards_are_idempotent() {
    let (repo, group) = fixture().await;
    let uid = 7_000_000_001_i64;
    let entry = PointsLedger {
        id: format!("{group}-credit"),
        group_id: group.clone(),
        tg_user_id: uid,
        delta: 50,
        balance_after: 0,
        source: "test".into(),
        remark: "fixture".into(),
        created_at: 1,
    };
    let mut tasks = JoinSet::new();
    for _ in 0..20 {
        let repo = repo.clone();
        let entry = entry.clone();
        tasks.spawn(async move { repo.atomic_adjust_points(&entry).await });
    }
    while let Some(result) = tasks.join_next().await {
        assert_eq!(result.unwrap().unwrap(), 50);
    }
    let mut tasks = JoinSet::new();
    for i in 0..20 {
        let repo = repo.clone();
        let group = group.clone();
        tasks.spawn(async move {
            let rec = CheckinRecord {
                id: format!("{group}-checkin-{i}"),
                group_id: group,
                tg_user_id: uid,
                checkin_date: "2026-12-06".into(),
                is_makeup: false,
                points_earned: 10,
                created_at: 100,
            };
            repo.atomic_award_checkin(&rec, "2026-12-06", "2026-12-05", 3, 9)
                .await
        });
    }
    let mut count = 0;
    while let Some(result) = tasks.join_next().await {
        if result.unwrap().unwrap().is_some() {
            count += 1;
        }
    }
    assert_eq!(count, 1);
    let mut tasks = JoinSet::new();
    for _ in 0..20 {
        let repo = repo.clone();
        let mut e = entry.clone();
        e.id = format!("{group}-message");
        e.delta = 3;
        e.created_at = 200;
        tasks.spawn(async move {
            repo.atomic_award_message_points(&e, "2026-12-06", 0, 10)
                .await
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap().unwrap();
    }
    let member = repo.get_member(&group, uid).await.unwrap().unwrap();
    assert_eq!(
        (member.points, member.total_checkins, member.message_count),
        (63, 1, 1)
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM points_ledger WHERE group_id=$1")
        .bind(&group)
        .fetch_one(&repo.pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
    let mut over = entry.clone();
    over.id = format!("{group}-overdraft");
    over.delta = -64;
    assert!(repo.atomic_adjust_points(&over).await.is_err());
    assert_eq!(
        repo.get_member(&group, uid).await.unwrap().unwrap().points,
        63
    );
}

#[tokio::test]
#[ignore = "requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn business_queries_roundtrip_and_tenant_stats() {
    let (repo, prefix) = fixture().await;
    let owner = format!("{prefix}-owner");
    let bot = format!("{prefix}-bot");
    let group = format!("{prefix}-group");
    let lottery = format!("{prefix}-lottery");
    let uid = 8_000_000_001_i64;
    sqlx::query("INSERT INTO bots(id,owner_user_id,name,token_encrypted,webhook_secret,created_at,updated_at) VALUES($1,$2,'fixture','fixture','fixture',1,1)")
        .bind(&bot).bind(&owner).execute(&repo.pool).await.unwrap();
    sqlx::query(
        "INSERT INTO groups(id,bot_id,tg_chat_id,created_at,updated_at) VALUES($1,$2,$3,1,1)",
    )
    .bind(&group)
    .bind(&bot)
    .bind(-uid)
    .execute(&repo.pool)
    .await
    .unwrap();
    repo.grant_group_access(&GroupAccessGrant { group_id:group.clone(),user_id:owner.clone(),granted_by:"fixture".into(),created_at:1 }).await.unwrap();
    sqlx::query("INSERT INTO lotteries(id,bot_id,group_id,tg_chat_id,title,prize,created_at) VALUES($1,$2,$3,$4,'lottery','prize',1)")
        .bind(&lottery).bind(&bot).bind(&group).bind(-uid).execute(&repo.pool).await.unwrap();
    let draw_entry = LotteryEntry {
        id: format!("{prefix}-entry"),
        lottery_id: lottery.clone(),
        tg_user_id: uid,
        username: "name".into(),
        display_name: "display".into(),
        is_winner: false,
        prize_name: String::new(),
        redeem_code: String::new(),
        redeem_status: String::new(),
        redeemed_by: String::new(),
        redeemed_at: None,
        redeem_code_expires_at: None,
        created_at: 1,
    };
    assert!(repo.add_lottery_entry(&draw_entry).await.unwrap());
    assert!(!repo.add_lottery_entry(&draw_entry).await.unwrap());
    let draws = repo
        .list_lotteries(Some(&group), Some(&owner))
        .await
        .unwrap();
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].participant_count, 1);
    assert!(repo
        .list_lotteries(Some(&group), Some("wrong-owner"))
        .await
        .unwrap()
        .is_empty());
    repo.mark_lottery_winners(&lottery, &[(uid, "prize".into())])
        .await
        .unwrap();
    assert!(repo.list_lottery_entries(&lottery).await.unwrap()[0].is_winner);
    assert!(repo
        .list_user_winning_entries(&bot,uid, 1000)
        .await
        .unwrap()
        .iter()
        .any(|entry| entry.lottery_id == lottery));
    let reply = AutoReplyRule {
        id: format!("{prefix}-reply"),
        group_id: group.clone(),
        keyword: "hello".into(),
        match_type: "exact".into(),
        reply_text: "hi".into(),
        delete_trigger: true,
        delete_after_secs: 2,
        cooldown_secs: 3,
        priority: 1,
        is_active: true,
        created_at: 1,
    };
    repo.create_auto_reply(&reply).await.unwrap();
    assert!(repo.list_auto_replies(&group).await.unwrap()[0].delete_trigger);
    repo.delete_auto_reply(&reply.id).await.unwrap();
    assert!(repo.list_auto_replies(&group).await.unwrap().is_empty());
    let broadcast = BroadcastTask {
        id: format!("{prefix}-broadcast"),
        bot_id: bot.clone(),
        created_by: owner.clone(),
        content: "test".into(),
        parse_mode: "HTML".into(),
        target_group_ids: vec![group.clone()],
        topic_id: Some(uid),
        status: "pending".into(),
        sent_count: 0,
        failed_count: 0,
        created_at: 1,
    };
    repo.create_broadcast(&broadcast).await.unwrap();
    let broadcasts = repo.list_broadcasts(Some(&owner), 10).await.unwrap();
    assert_eq!(broadcasts[0].target_group_ids, vec![group.clone()]);
    assert_eq!(broadcasts[0].topic_id, Some(uid));
    assert!(repo
        .list_broadcasts(Some("wrong-owner"), 10)
        .await
        .unwrap()
        .is_empty());
    let item = MallItem {
        id: format!("{prefix}-item"),
        group_id: group.clone(),
        title: "item".into(),
        description: String::new(),
        cost_points: 50,
        stock: 2,
        is_active: true,
        created_at: 1,
        updated_at: 1,
    };
    repo.create_mall_item(&item).await.unwrap();
    assert_eq!(
        repo.list_mall_items(&group, true).await.unwrap()[0].stock,
        2
    );
    assert_eq!(
        repo.get_mall_item(&item.id)
            .await
            .unwrap()
            .unwrap()
            .cost_points,
        50
    );
    let packet = RedPacket {
        id: format!("{prefix}-packet"),
        bot_id: bot.clone(),
        group_id: group.clone(),
        tg_chat_id: -uid,
        tg_message_id: 0,
        creator_tg_id: uid,
        creator_name: "creator".into(),
        packet_type: "equal".into(),
        password: String::new(),
        total_points: 10,
        remaining_points: 10,
        total_count: 2,
        remaining_count: 2,
        expires_at: 1000,
        status: "active".into(),
        created_at: 1,
    };
    repo.create_red_packet(&packet).await.unwrap();
    assert_eq!(
        repo.get_red_packet(&packet.id)
            .await
            .unwrap()
            .unwrap()
            .tg_chat_id,
        -uid
    );
    assert_eq!(repo.list_red_packets(&group, 10).await.unwrap().len(), 1);
    let stats = repo.get_dashboard_stats(Some(&owner)).await.unwrap();
    assert_eq!(
        (stats.total_bots, stats.total_groups, stats.active_lotteries),
        (1, 1, 1)
    );
    assert_eq!(
        repo.get_dashboard_stats(Some("wrong-owner"))
            .await
            .unwrap()
            .total_bots,
        0
    );
}
