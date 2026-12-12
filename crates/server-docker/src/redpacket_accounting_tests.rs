use super::*;
use async_trait::async_trait;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tagebot_core::engine::engagement::handle_create_red_packet;
use tagebot_core::models::{BotRecord, GroupRecord, GroupSettings};
use tagebot_core::state::AppState;
use tagebot_core::telegram::{Message, User as TelegramUser};
use tagebot_core::traits::{HttpClient, StorageRepo};
use tagebot_core::{INIT_SQL, PHASE2_SQL};

async fn fixture() -> (SqlitePool, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("tagebot-redpacket-{}.sqlite", Uuid::new_v4()));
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
    sqlx::raw_sql(PHASE2_SQL).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO group_members (id, group_id, tg_user_id, points, joined_at, updated_at) VALUES ('creator', 'group', 1, 1000, 1, 1)")
        .execute(&pool).await.unwrap();
    (pool, path)
}

async fn cleanup(pool: SqlitePool, path: std::path::PathBuf) {
    pool.close().await;
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{}-wal", path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", path.display()));
}

fn packet(id: &str, amount: i64, count: i64) -> RedPacket {
    RedPacket {
        id: id.into(),
        bot_id: "bot".into(),
        group_id: "group".into(),
        tg_chat_id: -100,
        tg_message_id: 0,
        creator_tg_id: 1,
        creator_name: "creator".into(),
        packet_type: "lucky".into(),
        password: String::new(),
        total_points: amount,
        remaining_points: amount,
        total_count: count,
        remaining_count: count,
        expires_at: 1000,
        status: "active".into(),
        created_at: 10,
    }
}

fn claim(packet: &str, user: i64, amount: i64) -> RedPacketClaim {
    RedPacketClaim {
        id: format!("claim-{user}"),
        packet_id: packet.into(),
        tg_user_id: user,
        display_name: format!("user-{user}"),
        amount,
        created_at: 100,
    }
}

async fn scalar(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn creation_is_idempotent_and_rejects_insufficient_balance() {
    let (pool, path) = fixture().await;
    let p = packet("packet-1", 750, 5);
    assert!(create_packet(&pool, &p).await.unwrap());
    assert!(!create_packet(&pool, &p).await.unwrap());
    assert!(matches!(
        create_packet(&pool, &packet("packet-1", 700, 5)).await,
        Err(AppError::Conflict(_))
    ));
    assert!(matches!(
        create_packet(&pool, &packet("packet-2", 300, 3)).await,
        Err(AppError::BadRequest(_))
    ));
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='creator'").await,
        250
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM red_packets").await, 1);
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 1);
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM scheduled_jobs").await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn parallel_claims_remain_unique_and_conserve_the_whole_packet() {
    let (pool, path) = fixture().await;
    assert!(create_packet(&pool, &packet("packet-1", 100, 10))
        .await
        .unwrap());
    let mut tasks = Vec::new();
    for user in 10..60 {
        let pool = pool.clone();
        tasks.push(tokio::spawn(async move {
            claim_packet(&pool, "packet-1", &claim("packet-1", user, 1)).await
        }));
    }
    let mut winners = Vec::new();
    for task in tasks {
        if let Some((_, amount, _)) = task.await.unwrap().unwrap() {
            winners.push(amount);
        }
    }
    assert_eq!(winners.len(), 10);
    assert_eq!(winners.iter().sum::<i64>(), 100);
    assert_eq!(
        scalar(&pool, "SELECT COALESCE(SUM(points),0) FROM group_members").await,
        1000
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM red_packet_claims").await,
        10
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT remaining_points FROM red_packets WHERE id='packet-1'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM points_ledger WHERE source='red_packet_claim'"
        )
        .await,
        10
    );
    assert!(claim_packet(&pool, "packet-1", &claim("packet-1", 10, 1))
        .await
        .unwrap()
        .is_none());
    cleanup(pool, path).await;
}

#[tokio::test]
async fn claim_and_expiry_race_never_create_or_lose_points() {
    let (pool, path) = fixture().await;
    assert!(create_packet(&pool, &packet("packet-1", 100, 2))
        .await
        .unwrap());
    let p1 = pool.clone();
    let p2 = pool.clone();
    let (first, second) = tokio::join!(
        async move {
            claim_packet(&p1, "packet-1", &claim("packet-1", 10, 25))
                .await
                .unwrap()
        },
        async move { expire_packet(&p2, "packet-1", 1000).await.unwrap() },
    );
    let refund = second.unwrap().1;
    let claimed = first.map(|(_, amount, _)| amount).unwrap_or(0);
    assert_eq!(refund + claimed, 100);
    assert_eq!(
        scalar(&pool, "SELECT SUM(points) FROM group_members").await,
        1000
    );
    assert!(expire_packet(&pool, "packet-1", 1000)
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM points_ledger WHERE source='red_packet_refund'"
        )
        .await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn simultaneous_duplicate_claims_credit_the_user_only_once() {
    let (pool, path) = fixture().await;
    assert!(create_packet(&pool, &packet("packet-1", 100, 5))
        .await
        .unwrap());
    let p1 = pool.clone();
    let p2 = pool.clone();
    let (first, second) = tokio::join!(
        async move {
            claim_packet(&p1, "packet-1", &claim("packet-1", 10, 20))
                .await
                .unwrap()
        },
        async move {
            claim_packet(&p2, "packet-1", &claim("packet-1", 10, 20))
                .await
                .unwrap()
        },
    );
    assert_eq!(
        usize::from(first.is_some()) + usize::from(second.is_some()),
        1
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM red_packet_claims").await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM points_ledger WHERE source='red_packet_claim'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT points FROM group_members WHERE tg_user_id=10"
        )
        .await,
        20
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT remaining_points FROM red_packets WHERE id='packet-1'"
        )
        .await,
        80
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn failure_at_each_stage_rolls_back_all_accounting_changes() {
    let (pool, path) = fixture().await;
    sqlx::raw_sql("CREATE TRIGGER fail_job BEFORE INSERT ON scheduled_jobs BEGIN SELECT RAISE(ABORT, 'injected failure'); END;")
        .execute(&pool).await.unwrap();
    assert!(create_packet(&pool, &packet("packet-1", 100, 2))
        .await
        .is_err());
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='creator'").await,
        1000
    );
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 0);
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM red_packets").await, 0);
    sqlx::raw_sql("DROP TRIGGER fail_job;")
        .execute(&pool)
        .await
        .unwrap();
    assert!(create_packet(&pool, &packet("packet-1", 100, 2))
        .await
        .unwrap());
    sqlx::raw_sql("CREATE TRIGGER fail_claim BEFORE INSERT ON points_ledger WHEN NEW.source='red_packet_claim' BEGIN SELECT RAISE(ABORT, 'injected failure'); END;")
        .execute(&pool).await.unwrap();
    assert!(claim_packet(&pool, "packet-1", &claim("packet-1", 10, 50))
        .await
        .is_err());
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM red_packet_claims").await,
        0
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT remaining_points FROM red_packets WHERE id='packet-1'"
        )
        .await,
        100
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM group_members WHERE tg_user_id=10"
        )
        .await,
        0
    );
    sqlx::raw_sql("DROP TRIGGER fail_claim; CREATE TRIGGER fail_refund BEFORE INSERT ON points_ledger WHEN NEW.source='red_packet_refund' BEGIN SELECT RAISE(ABORT, 'injected failure'); END;")
        .execute(&pool).await.unwrap();
    assert!(expire_packet(&pool, "packet-1", 1000).await.is_err());
    assert_eq!(
        scalar(
            &pool,
            "SELECT remaining_points FROM red_packets WHERE id='packet-1'"
        )
        .await,
        100
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='creator'").await,
        900
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM red_packets WHERE status='active'"
        )
        .await,
        1
    );
    cleanup(pool, path).await;
}

#[tokio::test]
async fn unpublished_cancellation_refunds_once_and_published_packets_cannot_be_cancelled() {
    let (pool, path) = fixture().await;
    assert!(create_packet(&pool, &packet("packet-1", 100, 2))
        .await
        .unwrap());
    assert_eq!(
        cancel_unpublished_packet(&pool, "packet-1", 11)
            .await
            .unwrap()
            .unwrap()
            .1,
        100
    );
    assert!(cancel_unpublished_packet(&pool, "packet-1", 12)
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='creator'").await,
        1000
    );
    assert!(create_packet(&pool, &packet("packet-2", 100, 2))
        .await
        .unwrap());
    sqlx::query("UPDATE red_packets SET tg_message_id=42 WHERE id='packet-2'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(cancel_unpublished_packet(&pool, "packet-2", 11)
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='creator'").await,
        900
    );
    cleanup(pool, path).await;
}

/// Mock Telegram never performs a network request. In the second mode, a
/// claimant arrives while sendMessage is still waiting for its response.
struct FakeTelegram {
    storage: Arc<crate::storage_sqlite::SqliteStorage>,
    fail_packet_send: bool,
    claim_during_send: bool,
    packet_sends: AtomicUsize,
}

#[async_trait]
impl HttpClient for FakeTelegram {
    async fn post_json(&self, url: &str, body: &serde_json::Value) -> AppResult<serde_json::Value> {
        if url.ends_with("/sendMessage") && body.get("reply_markup").is_some() {
            self.packet_sends.fetch_add(1, Ordering::SeqCst);
            if self.fail_packet_send {
                return Err(AppError::Telegram("simulated delivery failure".into()));
            }
            if self.claim_during_send {
                let callback = body["reply_markup"]["inline_keyboard"][0][0]["callback_data"]
                    .as_str()
                    .expect("packet callback");
                let packet_id = callback.strip_prefix("hb:claim:").expect("packet id");
                let claim = RedPacketClaim {
                    id: "racing-claim".into(),
                    packet_id: packet_id.into(),
                    tg_user_id: 10,
                    display_name: "claimant".into(),
                    amount: 10,
                    created_at: chrono::Utc::now().timestamp(),
                };
                assert!(self
                    .storage
                    .claim_packet_accounted(packet_id, &claim)
                    .await?
                    .is_some());
            }
        }
        Ok(
            serde_json::json!({"ok":true,"result":{"message_id":900,"date":1,"chat":{"id":-100,"type":"supergroup"}}}),
        )
    }

    async fn get_json(&self, _url: &str) -> AppResult<serde_json::Value> {
        Err(AppError::Telegram("unexpected mock GET".into()))
    }
}

async fn engine_fixture(
    path: &std::path::Path,
    fail_packet_send: bool,
    claim_during_send: bool,
) -> (
    AppState,
    Arc<FakeTelegram>,
    BotRecord,
    GroupRecord,
    Message,
    TelegramUser,
) {
    let db_url = format!("sqlite://{}", path.display().to_string().replace('\\', "/"));
    let storage = Arc::new(
        crate::storage_sqlite::SqliteStorage::connect(&db_url)
            .await
            .unwrap(),
    );
    let http = Arc::new(FakeTelegram {
        storage: storage.clone(),
        fail_packet_send,
        claim_during_send,
        packet_sends: AtomicUsize::new(0),
    });
    let state = AppState {
        storage,
        http: http.clone(),
        app_secret: "test-only-secret".into(),
        public_url: String::new(),
    };
    let bot = BotRecord {
        id: "bot".into(),
        owner_user_id: "owner".into(),
        name: "test bot".into(),
        username: String::new(),
        tg_bot_id: 1,
        token_encrypted: String::new(),
        webhook_secret: String::new(),
        webhook_url: String::new(),
        mode: "webhook".into(),
        is_active: true,
        last_error: None,
        created_at: 1,
        updated_at: 1,
    };
    let group = GroupRecord {
        id: "group".into(),
        bot_id: "bot".into(),
        tg_chat_id: -100,
        title: "test group".into(),
        chat_type: "supergroup".into(),
        is_forum: false,
        is_active: true,
        settings: GroupSettings::default(),
        created_at: 1,
        updated_at: 1,
    };
    let msg = serde_json::from_value(serde_json::json!({
        "message_id":12345,"date":1,"chat":{"id":-100,"type":"supergroup"}
    }))
    .unwrap();
    let sender =
        serde_json::from_value(serde_json::json!({"id":1,"first_name":"creator"})).unwrap();
    (state, http, bot, group, msg, sender)
}

#[tokio::test]
async fn engine_refunds_when_telegram_send_fails_and_retry_does_not_debit_again() {
    let (pool, path) = fixture().await;
    let (state, http, bot, group, msg, sender) = engine_fixture(&path, true, false).await;
    let member = state.storage.get_member("group", 1).await.unwrap().unwrap();
    let tg = state.tg_client_with_token("dummy-token".into());
    handle_create_red_packet(&state, &bot, &group, &tg, &msg, &sender, &member, "100 2")
        .await
        .unwrap();
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='creator'").await,
        1000
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM red_packets WHERE status='expired' AND remaining_points=0"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM points_ledger WHERE source='red_packet_send'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM points_ledger WHERE source='red_packet_refund'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT COUNT(*) FROM scheduled_jobs WHERE job_type='red_packet_expire'"
        )
        .await,
        1
    );
    handle_create_red_packet(&state, &bot, &group, &tg, &msg, &sender, &member, "100 2")
        .await
        .unwrap();
    assert_eq!(http.packet_sends.load(Ordering::SeqCst), 1);
    assert_eq!(scalar(&pool, "SELECT COUNT(*) FROM points_ledger").await, 2);
    drop(tg);
    drop(state);
    drop(http);
    cleanup(pool, path).await;
}

#[tokio::test]
async fn ephemeral_redpacket_commands_use_update_ids_and_publish_once() {
    let (pool,path)=fixture().await;
    let (state,http,bot,group,mut msg,sender)=engine_fixture(&path,false,false).await;
    let member=state.storage.get_member("group",1).await.unwrap().unwrap();
    let tg=state.tg_client_with_token("dummy-token".into());
    msg.message_id=0;msg.extra.insert("ephemeral_message_id".into(),serde_json::json!(7));
    msg.extra.insert("__tagebot_update_id".into(),serde_json::json!(501));
    handle_create_red_packet(&state,&bot,&group,&tg,&msg,&sender,&member,"100 2").await.unwrap();
    handle_create_red_packet(&state,&bot,&group,&tg,&msg,&sender,&member,"100 2").await.unwrap();
    msg.extra.insert("__tagebot_update_id".into(),serde_json::json!(502));
    handle_create_red_packet(&state,&bot,&group,&tg,&msg,&sender,&member,"100 2").await.unwrap();
    assert_eq!(scalar(&pool,"SELECT points FROM group_members WHERE id='creator'").await,800);
    assert_eq!(scalar(&pool,"SELECT COUNT(*) FROM red_packets").await,2);
    assert_eq!(http.packet_sends.load(Ordering::SeqCst),2);
    drop(state);pool.close().await;let _=std::fs::remove_file(path);
}

#[tokio::test]
async fn engine_message_id_update_does_not_undo_claim_during_send() {
    let (pool, path) = fixture().await;
    let (state, http, bot, group, msg, sender) = engine_fixture(&path, false, true).await;
    let member = state.storage.get_member("group", 1).await.unwrap().unwrap();
    let tg = state.tg_client_with_token("dummy-token".into());
    handle_create_red_packet(&state, &bot, &group, &tg, &msg, &sender, &member, "100 2")
        .await
        .unwrap();
    let packets = state.storage.list_red_packets("group", 10).await.unwrap();
    assert_eq!(packets.len(), 1);
    let packet = &packets[0];
    assert_eq!(
        (
            packet.tg_message_id,
            packet.remaining_points,
            packet.remaining_count
        ),
        (900, 90, 1)
    );
    assert_eq!(
        scalar(&pool, "SELECT points FROM group_members WHERE id='creator'").await,
        900
    );
    assert_eq!(
        scalar(
            &pool,
            "SELECT points FROM group_members WHERE tg_user_id=10"
        )
        .await,
        10
    );
    handle_create_red_packet(&state, &bot, &group, &tg, &msg, &sender, &member, "100 2")
        .await
        .unwrap();
    assert_eq!(http.packet_sends.load(Ordering::SeqCst), 1);
    let last_claim = RedPacketClaim {
        id: "last-claim".into(),
        packet_id: packet.id.clone(),
        tg_user_id: 11,
        display_name: "last".into(),
        amount: 1,
        created_at: chrono::Utc::now().timestamp(),
    };
    let (finished, amount, _) = state
        .storage
        .claim_packet_accounted(&packet.id, &last_claim)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (finished.status.as_str(), finished.remaining_points, amount),
        ("finished", 0, 90)
    );
    assert_eq!(
        scalar(&pool, "SELECT SUM(points) FROM group_members").await,
        1000
    );
    drop(tg);
    drop(state);
    drop(http);
    cleanup(pool, path).await;
}
