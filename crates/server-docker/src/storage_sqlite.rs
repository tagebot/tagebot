use async_trait::async_trait;
use sqlx::{sqlite::SqlitePoolOptions, Column, Row, SqlitePool};
use std::str::FromStr;
use tagebot_core::error::{AppError, AppResult};
use tagebot_core::models::*;
use tagebot_core::traits::StorageRepo;
use tagebot_core::{ENHANCEMENTS_SQL, INIT_SQL, PHASE1_SQL, PHASE2_SQL, PHASE3_SQL, MALL_ACCOUNTING_SQL, POINTS_MESSAGE_EVENTS_SQL, POINTS_TRANSFERS_SQL, CUSTOM_MEMBER_TAGS_SQL, GROUP_ACCESS_GRANTS_SQL, LEVEL_PERMISSION_WHITELIST_SQL, GROUP_CURFEW_SQL, TELEGRAM_GROUP_ACCESS_REQUESTS_SQL, LOTTERY_REDEEM_CODES_SQL, SERVICE_FEEDBACK_SQL, LOGIN_SECURITY_SQL};
use uuid::Uuid;

pub struct SqliteStorage {
    pool: SqlitePool,
}

impl SqliteStorage {
    pub async fn connect(db_url: &str) -> AppResult<Self> {
        let opts = sqlx::sqlite::SqliteConnectOptions::from_str(db_url)
            .map_err(|e| AppError::Storage(e.to_string()))?
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .synchronous(sqlx::sqlite::SqliteSynchronous::Normal)
            .busy_timeout(std::time::Duration::from_secs(10));

        let pool = SqlitePoolOptions::new()
            .max_connections(10)
            .connect_with(opts.clone())
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;

        // Run unified schema & phase 2 enhancements
        sqlx::raw_sql(INIT_SQL)
            .execute(&pool)
            .await
            .map_err(|e| AppError::Storage(format!("migration 0001 failed: {e}")))?;

        sqlx::raw_sql(ENHANCEMENTS_SQL)
            .execute(&pool)
            .await
            .map_err(|e| AppError::Storage(format!("migration 0002 failed: {e}")))?;

        sqlx::raw_sql(PHASE1_SQL)
            .execute(&pool)
            .await
            .map_err(|e| AppError::Storage(format!("migration 0003 failed: {e}")))?;

        sqlx::raw_sql(PHASE2_SQL)
            .execute(&pool)
            .await
            .map_err(|e| AppError::Storage(format!("migration 0004 failed: {e}")))?;

        sqlx::raw_sql(PHASE3_SQL)
            .execute(&pool)
            .await
            .map_err(|e| AppError::Storage(format!("migration 0005 failed: {e}")))?;

        sqlx::raw_sql(MALL_ACCOUNTING_SQL)
            .execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0006 failed: {e}")))?;
        sqlx::raw_sql(POINTS_MESSAGE_EVENTS_SQL)
            .execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0007 failed: {e}")))?;
        sqlx::raw_sql(POINTS_TRANSFERS_SQL)
            .execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0008 failed: {e}")))?;

        let member_columns = sqlx::query("PRAGMA table_info(group_members)").fetch_all(&pool).await.map_err(map_err)?;
        if !member_columns.iter().any(|row| row.get::<String, _>("name") == "custom_tag_ids_json") {
            sqlx::raw_sql(CUSTOM_MEMBER_TAGS_SQL).execute(&pool).await
                .map_err(|e| AppError::Storage(format!("migration 0009 failed: {e}")))?;
        }
        sqlx::raw_sql(GROUP_ACCESS_GRANTS_SQL).execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0010 failed: {e}")))?;
        sqlx::raw_sql(LEVEL_PERMISSION_WHITELIST_SQL).execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0011 failed: {e}")))?;
        sqlx::raw_sql(GROUP_CURFEW_SQL).execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0012 failed: {e}")))?;
        sqlx::raw_sql(TELEGRAM_GROUP_ACCESS_REQUESTS_SQL).execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0013 failed: {e}")))?;
        sqlx::raw_sql(LOTTERY_REDEEM_CODES_SQL).execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0014 failed: {e}")))?;
        sqlx::raw_sql(SERVICE_FEEDBACK_SQL).execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0015 failed: {e}")))?;
        migrate_feedback_group_scope(&pool).await?;
        sqlx::raw_sql(LOGIN_SECURITY_SQL).execute(&pool).await
            .map_err(|e| AppError::Storage(format!("migration 0017 failed: {e}")))?;

        // Safe additive column migrations for existing DBs
        let _ = sqlx::query("ALTER TABLE lotteries ADD COLUMN conditions_json TEXT NOT NULL DEFAULT '{}'")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE lottery_entries ADD COLUMN prize_name TEXT NOT NULL DEFAULT ''")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE lottery_entries ADD COLUMN redeem_code TEXT NOT NULL DEFAULT ''")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE lottery_entries ADD COLUMN redeem_status TEXT NOT NULL DEFAULT ''")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE lottery_entries ADD COLUMN redeemed_by TEXT NOT NULL DEFAULT ''")
            .execute(&pool)
            .await;
        let _ = sqlx::query("ALTER TABLE lottery_entries ADD COLUMN redeemed_at INTEGER")
            .execute(&pool)
            .await;

        // Schema changes can invalidate SQLite's cached SELECT * column metadata.
        // Reopen the pool after migrations so runtime statements use the final schema.
        pool.close().await;
        let pool = SqlitePoolOptions::new()
            .max_connections(10)
            .connect_with(opts)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;

        Ok(Self { pool })
    }
}

async fn migrate_feedback_group_scope(pool:&SqlitePool)->AppResult<()> {
    let indexes=sqlx::query("PRAGMA index_list(service_feedback_cases)").fetch_all(pool).await.map_err(map_err)?;
    let mut has_group_scoped_unique=false;
    for index in indexes {
        if index.get::<i64,_>("unique")!=1 {continue;}
        let name=index.get::<String,_>("name");
        let quoted=name.replace('"',"\"\"");
        let columns=sqlx::query(&format!("PRAGMA index_info(\"{quoted}\")")).fetch_all(pool).await.map_err(map_err)?;
        let names:Vec<String>=columns.iter().map(|row|row.get::<String,_>("name")).collect();
        if names.iter().map(String::as_str).collect::<Vec<_>>()==vec!["bot_id","group_id","source_type","source_id"] {has_group_scoped_unique=true;break;}
    }
    if !has_group_scoped_unique {
        let mut tx=pool.begin().await.map_err(map_err)?;
        sqlx::query("DROP INDEX IF EXISTS idx_service_feedback_due").execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("DROP INDEX IF EXISTS idx_service_feedback_user").execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("ALTER TABLE service_feedback_cases RENAME TO service_feedback_cases_legacy").execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("CREATE TABLE service_feedback_cases (id TEXT PRIMARY KEY,group_id TEXT NOT NULL,bot_id TEXT NOT NULL,tg_chat_id INTEGER NOT NULL,tg_user_id INTEGER NOT NULL,display_name TEXT NOT NULL DEFAULT '',source_type TEXT NOT NULL,source_id TEXT NOT NULL,service_name TEXT NOT NULL DEFAULT '',service_provider TEXT NOT NULL DEFAULT '',due_at INTEGER NOT NULL,status TEXT NOT NULL DEFAULT 'pending',notice_sent_at INTEGER,penalty_applied_at INTEGER,created_at INTEGER NOT NULL,UNIQUE(bot_id,group_id,source_type,source_id))").execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("INSERT INTO service_feedback_cases SELECT * FROM service_feedback_cases_legacy").execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("DROP TABLE service_feedback_cases_legacy").execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("CREATE INDEX idx_service_feedback_due ON service_feedback_cases(status,due_at)").execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("CREATE INDEX idx_service_feedback_user ON service_feedback_cases(bot_id,group_id,tg_user_id,status,due_at)").execute(&mut *tx).await.map_err(map_err)?;
        tx.commit().await.map_err(map_err)?;
    }
    let session_columns=sqlx::query("PRAGMA table_info(service_feedback_sessions)").fetch_all(pool).await.map_err(map_err)?;
    if !session_columns.iter().any(|row|row.get::<String,_>("name")=="group_id") {
        sqlx::query("ALTER TABLE service_feedback_sessions ADD COLUMN group_id TEXT NOT NULL DEFAULT ''").execute(pool).await.map_err(map_err)?;
        sqlx::query("UPDATE service_feedback_sessions SET group_id=COALESCE((SELECT group_id FROM service_feedback_cases WHERE id=service_feedback_sessions.case_id),'') WHERE group_id=''").execute(pool).await.map_err(map_err)?;
    }
    sqlx::raw_sql("CREATE INDEX IF NOT EXISTS idx_service_feedback_session_group ON service_feedback_sessions(bot_id,group_id,tg_user_id)").execute(pool).await.map_err(map_err)?;
    Ok(())
}

fn map_err(e: sqlx::Error) -> AppError {
    AppError::Storage(e.to_string())
}

fn lottery_entry_from_row(r: &sqlx::sqlite::SqliteRow) -> LotteryEntry {
    LotteryEntry {
        id:r.get("id"),lottery_id:r.get("lottery_id"),tg_user_id:r.get("tg_user_id"),username:r.get("username"),display_name:r.get("display_name"),
        is_winner:r.get::<i64,_>("is_winner")!=0,prize_name:r.try_get("prize_name").unwrap_or_default(),
        redeem_code:r.try_get::<String,_>("current_redeem_code").or_else(|_|r.try_get("redeem_code")).unwrap_or_default(),
        redeem_status:r.try_get("redeem_status").unwrap_or_default(),redeemed_by:r.try_get("redeemed_by").unwrap_or_default(),
        redeemed_at:r.try_get("redeemed_at").ok().flatten(),redeem_code_expires_at:r.try_get("redeem_code_expires_at").ok().flatten(),created_at:r.get("created_at"),
    }
}
fn feedback_case_from_row(r:&sqlx::sqlite::SqliteRow)->ServiceFeedbackCase {
    ServiceFeedbackCase{id:r.get("id"),group_id:r.get("group_id"),bot_id:r.get("bot_id"),tg_chat_id:r.get("tg_chat_id"),tg_user_id:r.get("tg_user_id"),display_name:r.get("display_name"),source_type:r.get("source_type"),source_id:r.get("source_id"),service_name:r.get("service_name"),service_provider:r.get("service_provider"),due_at:r.get("due_at"),status:r.get("status"),notice_sent_at:r.try_get("notice_sent_at").ok().flatten(),penalty_applied_at:r.try_get("penalty_applied_at").ok().flatten(),created_at:r.get("created_at")}
}
fn feedback_report_from_row(r:&sqlx::sqlite::SqliteRow)->ServiceFeedbackReport {
    ServiceFeedbackReport{id:r.get("id"),case_id:r.get("case_id"),group_id:r.get("group_id"),bot_id:r.get("bot_id"),tg_user_id:r.get("tg_user_id"),satisfaction_rating:r.get("satisfaction_rating"),service_quality_rating:r.get("service_quality_rating"),staff_quality_rating:r.get("staff_quality_rating"),report_text:r.get("report_text"),created_at:r.get("created_at")}
}
fn feedback_session_from_row(r:&sqlx::sqlite::SqliteRow)->ServiceFeedbackSession {
    ServiceFeedbackSession{bot_id:r.get("bot_id"),group_id:r.get("group_id"),tg_user_id:r.get("tg_user_id"),case_id:r.get("case_id"),satisfaction_rating:r.try_get("satisfaction_rating").ok().flatten(),service_quality_rating:r.try_get("service_quality_rating").ok().flatten(),staff_quality_rating:r.try_get("staff_quality_rating").ok().flatten(),updated_at:r.get("updated_at")}
}

#[cfg(test)]
#[path = "storage_sqlite_tests.rs"]
mod storage_sqlite_tests;

#[cfg(test)]
#[path = "storage_points_tests.rs"]
mod storage_points_tests;

#[cfg(test)]
#[path = "storage_upgrade_tests.rs"]
mod storage_upgrade_tests;

#[cfg(test)]
mod account_update_tests {
    use super::*;

    #[tokio::test]
    async fn stale_account_writes_are_rejected() {
        let pool = SqlitePoolOptions::new().max_connections(1)
            .connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE users (id TEXT PRIMARY KEY, username TEXT, password_hash TEXT, role TEXT, totp_secret TEXT, totp_enabled INTEGER, telegram_id INTEGER, is_active INTEGER, created_at INTEGER, updated_at INTEGER)")
            .execute(&pool).await.unwrap();
        let repo = SqliteStorage { pool };
        let initial = User {
            id: "u".into(), username: "alice".into(), password_hash: "hash".into(),
            role: "super_admin".into(), totp_secret: None, totp_enabled: false,
            telegram_id: None, is_active: true, created_at: 1, updated_at: 2,
        };
        repo.create_user(&initial).await.unwrap();
        let mut disabled = initial.clone();
        disabled.is_active = false;
        disabled.updated_at = 3;
        repo.update_user(&disabled, 2).await.unwrap();
        let mut stale = initial.clone();
        stale.password_hash = "different".into();
        stale.updated_at = 3;
        assert!(matches!(repo.update_user(&stale, 2).await, Err(AppError::Conflict(_))));
        let stored = repo.get_user_by_id("u").await.unwrap().unwrap();
        assert!(!stored.is_active);
        assert_eq!(stored.password_hash, "hash");
    }
}

fn row_to_user(r: &sqlx::sqlite::SqliteRow) -> User {
    User {
        id: r.get("id"),
        username: r.get("username"),
        password_hash: r.get("password_hash"),
        role: r.get("role"),
        totp_secret: r.get("totp_secret"),
        totp_enabled: r.get::<i64, _>("totp_enabled") != 0,
        telegram_id: r.get("telegram_id"),
        is_active: r.get::<i64, _>("is_active") != 0,
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

fn row_to_bot(r: &sqlx::sqlite::SqliteRow) -> BotRecord {
    BotRecord {
        id: r.get("id"),
        owner_user_id: r.get("owner_user_id"),
        name: r.get("name"),
        username: r.get("username"),
        tg_bot_id: r.get("tg_bot_id"),
        token_encrypted: r.get("token_encrypted"),
        webhook_secret: r.get("webhook_secret"),
        webhook_url: r.get("webhook_url"),
        mode: r.get("mode"),
        is_active: r.get::<i64, _>("is_active") != 0,
        last_error: r.get("last_error"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

fn row_to_group(r: &sqlx::sqlite::SqliteRow) -> GroupRecord {
    let settings_str: String = r.get("settings_json");
    let settings: GroupSettings = serde_json::from_str(&settings_str).unwrap_or_default();
    GroupRecord {
        id: r.get("id"),
        bot_id: r.get("bot_id"),
        tg_chat_id: r.get("tg_chat_id"),
        title: r.get("title"),
        chat_type: r.get("chat_type"),
        is_forum: r.get::<i64, _>("is_forum") != 0,
        is_active: r.get::<i64, _>("is_active") != 0,
        settings,
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

fn row_to_member(r: &sqlx::sqlite::SqliteRow) -> GroupMember {
    let custom_tag_ids = if r.columns().iter().any(|column| column.name() == "custom_tag_ids_json") {
        serde_json::from_str(r.get::<String, _>("custom_tag_ids_json").as_str()).unwrap_or_default()
    } else {
        Vec::new()
    };

    GroupMember {
        id: r.get("id"),
        group_id: r.get("group_id"),
        tg_user_id: r.get("tg_user_id"),
        username: r.get("username"),
        first_name: r.get("first_name"),
        last_name: r.get("last_name"),
        points: r.get("points"),
        total_checkins: r.get("total_checkins"),
        checkin_streak: r.get("checkin_streak"),
        last_checkin_date: r.get("last_checkin_date"),
        warns_count: r.get("warns_count"),
        is_whitelisted: r.get::<i64, _>("is_whitelisted") != 0,
        is_banned: r.get::<i64, _>("is_banned") != 0,
        is_muted: r.get::<i64, _>("is_muted") != 0,
        message_count: r.get("message_count"),
        last_points_msg_at: r.get("last_points_msg_at"),
        daily_msg_points: r.get("daily_msg_points"),
        daily_msg_points_date: r.get("daily_msg_points_date"),
        invited_by_tg_id: r.get("invited_by_tg_id"),
        custom_tag_ids,
        joined_at: r.get("joined_at"),
        updated_at: r.get("updated_at"),
    }
}

fn row_to_verification(r: &sqlx::sqlite::SqliteRow) -> PendingVerification {
    PendingVerification {
        id: r.get("id"),
        bot_id: r.get("bot_id"),
        group_id: r.get("group_id"),
        tg_chat_id: r.get("tg_chat_id"),
        tg_user_id: r.get("tg_user_id"),
        verify_msg_id: r.get("verify_msg_id"),
        challenge_type: r.get("challenge_type"),
        expected_answer: r.get("expected_answer"),
        attempts: r.get("attempts"),
        max_attempts: r.get("max_attempts"),
        expires_at: r.get("expires_at"),
        status: r.get("status"),
        created_at: r.get("created_at"),
    }
}

fn row_to_lottery(r: &sqlx::sqlite::SqliteRow) -> Lottery {
    let cond_str: String = r.try_get("conditions_json").unwrap_or_else(|_| "{}".into());
    let conditions: LotteryConditions = serde_json::from_str(&cond_str).unwrap_or_default();
    Lottery {
        id: r.get("id"),
        bot_id: r.get("bot_id"),
        group_id: r.get("group_id"),
        tg_chat_id: r.get("tg_chat_id"),
        tg_message_id: r.get("tg_message_id"),
        title: r.get("title"),
        description: r.get("description"),
        prize: r.get("prize"),
        winner_count: r.get("winner_count"),
        cost_points: r.get("cost_points"),
        min_points: r.get("min_points"),
        draw_type: r.get("draw_type"),
        draw_at: r.get("draw_at"),
        max_participants: r.get("max_participants"),
        conditions,
        prizes: Vec::new(),
        status: r.get("status"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
        drawn_at: r.get("drawn_at"),
        participant_count: r.try_get("participant_count").unwrap_or(0),
    }
}

fn row_to_mall_item(r: &sqlx::sqlite::SqliteRow) -> MallItem {
    MallItem {
        id: r.get("id"),
        group_id: r.get("group_id"),
        title: r.get("title"),
        description: r.get("description"),
        cost_points: r.get("cost_points"),
        stock: r.get("stock"),
        is_active: r.get::<i64, _>("is_active") != 0,
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

fn row_to_redemption(r: &sqlx::sqlite::SqliteRow) -> MallRedemption {
    MallRedemption {
        id: r.get("id"),
        item_id: r.get("item_id"),
        item_title: r.get("item_title"),
        group_id: r.get("group_id"),
        tg_user_id: r.get("tg_user_id"),
        display_name: r.get("display_name"),
        cost_points: r.get("cost_points"),
        redeem_code: r.get("redeem_code"),
        status: r.get("status"),
        used_by: r.get("used_by"),
        used_at: r.get("used_at"),
        created_at: r.get("created_at"),
    }
}

#[async_trait]
impl StorageRepo for SqliteStorage {
    async fn get_curfew_state(&self, tg_chat_id: i64) -> AppResult<Option<CurfewState>> {
        let row=sqlx::query("SELECT * FROM group_curfew_state WHERE tg_chat_id=?").bind(tg_chat_id).fetch_optional(&self.pool).await.map_err(map_err)?;
        Ok(row.map(|r| CurfewState{tg_chat_id:r.get("tg_chat_id"),group_id:r.get("group_id"),bot_id:r.get("bot_id"),phase:r.get("phase"),original_json:r.get("original_json"),applied_json:r.get("applied_json"),override_value:r.get("override_value"),override_until:r.get("override_until"),lease_token:r.get("lease_token"),lease_until:r.get("lease_until"),last_error:r.get("last_error")}))
    }
    async fn claim_curfew(&self, group_id:&str, bot_id:&str, chat:i64, token:&str, now:i64)->AppResult<bool> {
        sqlx::query("INSERT INTO group_curfew_state(tg_chat_id,group_id,bot_id,lease_token,lease_until) VALUES(?,?,?,?,?) ON CONFLICT(tg_chat_id) DO UPDATE SET original_json=CASE WHEN group_id=excluded.group_id THEN original_json ELSE '' END, applied_json=CASE WHEN group_id=excluded.group_id THEN applied_json ELSE '' END, override_value=CASE WHEN group_id=excluded.group_id THEN override_value ELSE NULL END, override_until=CASE WHEN group_id=excluded.group_id THEN override_until ELSE NULL END, group_id=excluded.group_id, bot_id=excluded.bot_id, lease_token=excluded.lease_token,lease_until=excluded.lease_until WHERE lease_until<=? AND (phase='off' OR (group_id=excluded.group_id AND bot_id=excluded.bot_id))")
            .bind(chat).bind(group_id).bind(bot_id).bind(token).bind(now+300).bind(now).execute(&self.pool).await.map_err(map_err)?;
        Ok(self.get_curfew_state(chat).await?.is_some_and(|s| s.lease_token==token))
    }
    async fn save_curfew_state(&self, s:&CurfewState)->AppResult<()> {
        let n=sqlx::query("UPDATE group_curfew_state SET phase=?,original_json=?,applied_json=?,override_value=?,override_until=?,last_error=? WHERE tg_chat_id=? AND lease_token=?").bind(&s.phase).bind(&s.original_json).bind(&s.applied_json).bind(s.override_value).bind(s.override_until).bind(&s.last_error).bind(s.tg_chat_id).bind(&s.lease_token).execute(&self.pool).await.map_err(map_err)?.rows_affected();
        if n!=1 { return Err(AppError::Conflict("宵禁操作锁已失效，请重试".into())); } Ok(())
    }
    async fn release_curfew(&self, chat:i64, token:&str)->AppResult<()> { sqlx::query("UPDATE group_curfew_state SET lease_token='',lease_until=0 WHERE tg_chat_id=? AND lease_token=?").bind(chat).bind(token).execute(&self.pool).await.map_err(map_err)?; Ok(()) }
    async fn has_level_permission_whitelist(&self, group_id: &str, tg_user_id: i64) -> AppResult<bool> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM level_permission_whitelist WHERE group_id=? AND tg_user_id=?").bind(group_id).bind(tg_user_id).fetch_one(&self.pool).await.map_err(map_err)?;
        Ok(count > 0)
    }
    async fn set_level_permission_whitelist(&self, group_id: &str, tg_user_id: i64, enabled: bool, now: i64) -> AppResult<()> {
        if enabled { sqlx::query("INSERT INTO level_permission_whitelist(group_id,tg_user_id,created_at) VALUES(?,?,?) ON CONFLICT(group_id,tg_user_id) DO NOTHING").bind(group_id).bind(tg_user_id).bind(now).execute(&self.pool).await.map_err(map_err)?; }
        else { sqlx::query("DELETE FROM level_permission_whitelist WHERE group_id=? AND tg_user_id=?").bind(group_id).bind(tg_user_id).execute(&self.pool).await.map_err(map_err)?; }
        Ok(())
    }
    async fn get_system_settings(&self) -> AppResult<SystemSettings> {
        let row = sqlx::query("SELECT value_json FROM system_settings WHERE key = 'global'")
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        if let Some(r) = row {
            let s: String = r.get("value_json");
            Ok(serde_json::from_str(&s).unwrap_or_default())
        } else {
            Ok(SystemSettings::default())
        }
    }

    async fn save_system_settings(&self, settings: &SystemSettings) -> AppResult<()> {
        let val = serde_json::to_string(settings).unwrap_or_else(|_| "{}".into());
        sqlx::query(
            "INSERT INTO system_settings (key, value_json, updated_at) VALUES ('global', ?, ?)
             ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
        )
        .bind(val)
        .bind(chrono::Utc::now().timestamp())
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_login_ip_security(&self, ip: &str) -> AppResult<Option<LoginIpSecurityState>> {
        let row = sqlx::query("SELECT * FROM login_ip_security WHERE ip_address=?")
            .bind(ip).fetch_optional(&self.pool).await.map_err(map_err)?;
        Ok(row.map(|r| LoginIpSecurityState {
            ip_address: r.get("ip_address"), failure_count: r.get("failure_count"),
            window_started_at: r.get("window_started_at"), blocked_until: r.get("blocked_until"),
            manual_block: r.get::<i64, _>("manual_block") != 0, reason: r.get("reason"), updated_at: r.get("updated_at"),
        }))
    }

    async fn record_login_ip_failure(&self, ip: &str, now: i64, window: i64, max_failures: i64, ban: i64) -> AppResult<LoginIpSecurityState> {
        sqlx::query("DELETE FROM login_captcha_challenges WHERE expires_at<=?").bind(now).execute(&self.pool).await.map_err(map_err)?;
        sqlx::query("DELETE FROM login_ip_security WHERE manual_block=0 AND updated_at<? AND blocked_until<?")
            .bind(now.saturating_sub(30 * 86400)).bind(now).execute(&self.pool).await.map_err(map_err)?;
        sqlx::query("INSERT INTO login_ip_security(ip_address,failure_count,window_started_at,blocked_until,manual_block,reason,updated_at) VALUES(?,1,?,CASE WHEN ?<=1 THEN ?+? ELSE 0 END,0,'',?) ON CONFLICT(ip_address) DO UPDATE SET failure_count=CASE WHEN login_ip_security.window_started_at<=?-? THEN 1 ELSE login_ip_security.failure_count+1 END, window_started_at=CASE WHEN login_ip_security.window_started_at<=?-? THEN excluded.window_started_at ELSE login_ip_security.window_started_at END, blocked_until=CASE WHEN login_ip_security.manual_block=1 THEN login_ip_security.blocked_until WHEN login_ip_security.window_started_at<=?-? THEN CASE WHEN ?<=1 THEN ?+? ELSE 0 END WHEN login_ip_security.failure_count+1>=? THEN MAX(login_ip_security.blocked_until,?+?) ELSE login_ip_security.blocked_until END, updated_at=excluded.updated_at")
            .bind(ip).bind(now).bind(max_failures).bind(now).bind(ban).bind(now)
            .bind(now).bind(window).bind(now).bind(window).bind(now).bind(window)
            .bind(max_failures).bind(now).bind(ban).bind(max_failures).bind(now).bind(ban).execute(&self.pool).await.map_err(map_err)?;
        self.get_login_ip_security(ip).await?.ok_or_else(|| AppError::Storage("Login IP state was not persisted".into()))
    }

    async fn clear_login_ip_failures(&self, ip: &str, _now: i64) -> AppResult<()> {
        sqlx::query("DELETE FROM login_ip_security WHERE ip_address=? AND manual_block=0").bind(ip).execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }

    async fn list_login_ip_security(&self, limit: i64) -> AppResult<Vec<LoginIpSecurityState>> {
        let rows = sqlx::query("SELECT * FROM login_ip_security ORDER BY manual_block DESC, blocked_until DESC, updated_at DESC LIMIT ?")
            .bind(limit.clamp(1, 500)).fetch_all(&self.pool).await.map_err(map_err)?;
        Ok(rows.into_iter().map(|r| LoginIpSecurityState {
            ip_address: r.get("ip_address"), failure_count: r.get("failure_count"),
            window_started_at: r.get("window_started_at"), blocked_until: r.get("blocked_until"),
            manual_block: r.get::<i64, _>("manual_block") != 0, reason: r.get("reason"), updated_at: r.get("updated_at"),
        }).collect())
    }

    async fn set_login_ip_block(&self, ip: &str, blocked: bool, reason: &str, now: i64) -> AppResult<()> {
        if blocked {
            sqlx::query("INSERT INTO login_ip_security(ip_address,manual_block,reason,updated_at) VALUES(?,1,?,?) ON CONFLICT(ip_address) DO UPDATE SET manual_block=1,reason=excluded.reason,updated_at=excluded.updated_at")
                .bind(ip).bind(reason).bind(now).execute(&self.pool).await.map_err(map_err)?;
        } else {
            sqlx::query("UPDATE login_ip_security SET manual_block=0,reason='',failure_count=0,window_started_at=0,blocked_until=0,updated_at=? WHERE ip_address=?")
                .bind(now).bind(ip).execute(&self.pool).await.map_err(map_err)?;
        }
        Ok(())
    }

    async fn create_login_captcha(&self, challenge: &LoginCaptchaChallenge) -> AppResult<()> {
        sqlx::query("DELETE FROM login_captcha_challenges WHERE expires_at<=?").bind(chrono::Utc::now().timestamp()).execute(&self.pool).await.map_err(map_err)?;
        sqlx::query("INSERT INTO login_captcha_challenges(id,ip_address,answer_hash,question,expires_at) VALUES(?,?,?,?,?)")
            .bind(&challenge.id).bind(&challenge.ip_address).bind(&challenge.answer_hash).bind(&challenge.question).bind(challenge.expires_at)
            .execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }

    async fn get_active_login_captcha(&self, ip: &str, now: i64) -> AppResult<Option<LoginCaptchaChallenge>> {
        let row = sqlx::query("SELECT id,ip_address,answer_hash,question,expires_at FROM login_captcha_challenges WHERE ip_address=? AND expires_at>? AND consumed_at IS NULL ORDER BY expires_at DESC LIMIT 1")
            .bind(ip).bind(now).fetch_optional(&self.pool).await.map_err(map_err)?;
        Ok(row.map(|r| LoginCaptchaChallenge {
            id: r.get("id"), ip_address: r.get("ip_address"), answer_hash: r.get("answer_hash"),
            question: r.get("question"), expires_at: r.get("expires_at"),
        }))
    }

    async fn consume_login_captcha(&self, id: &str, ip: &str, answer_hash: &str, now: i64) -> AppResult<bool> {
        let result = sqlx::query("UPDATE login_captcha_challenges SET consumed_at=? WHERE id=? AND ip_address=? AND answer_hash=? AND expires_at>? AND consumed_at IS NULL")
            .bind(now).bind(id).bind(ip).bind(answer_hash).bind(now).execute(&self.pool).await.map_err(map_err)?;
        Ok(result.rows_affected() == 1)
    }

    async fn create_telegram_login_ticket(&self, ticket: &TelegramLoginTicket) -> AppResult<()> {
        let now = chrono::Utc::now().timestamp();
        sqlx::query("DELETE FROM telegram_login_tickets WHERE expires_at<=? OR consumed_at IS NOT NULL")
            .bind(now).execute(&self.pool).await.map_err(map_err)?;
        sqlx::query("INSERT INTO telegram_login_tickets(token_hash,bot_id,group_id,telegram_id,expires_at,consumed_at) VALUES(?,?,?,?,?,NULL)")
            .bind(&ticket.token_hash).bind(&ticket.bot_id).bind(&ticket.group_id).bind(ticket.telegram_id).bind(ticket.expires_at)
            .execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }

    async fn get_telegram_login_ticket(&self, token_hash: &str, now: i64) -> AppResult<Option<TelegramLoginTicket>> {
        let row = sqlx::query("SELECT * FROM telegram_login_tickets WHERE token_hash=? AND expires_at>? AND consumed_at IS NULL")
            .bind(token_hash).bind(now).fetch_optional(&self.pool).await.map_err(map_err)?;
        Ok(row.map(|r| TelegramLoginTicket {
            token_hash: r.get("token_hash"), bot_id: r.get("bot_id"), group_id: r.get("group_id"),
            telegram_id: r.get("telegram_id"), expires_at: r.get("expires_at"), consumed_at: r.get("consumed_at"),
        }))
    }

    async fn consume_telegram_login_ticket(&self, token_hash: &str, now: i64) -> AppResult<Option<TelegramLoginTicket>> {
        let row = sqlx::query("UPDATE telegram_login_tickets SET consumed_at=? WHERE token_hash=? AND expires_at>? AND consumed_at IS NULL RETURNING token_hash,bot_id,group_id,telegram_id,expires_at,consumed_at")
            .bind(now).bind(token_hash).bind(now).fetch_optional(&self.pool).await.map_err(map_err)?;
        Ok(row.map(|r| TelegramLoginTicket {
            token_hash: r.get("token_hash"), bot_id: r.get("bot_id"), group_id: r.get("group_id"),
            telegram_id: r.get("telegram_id"), expires_at: r.get("expires_at"), consumed_at: r.get("consumed_at"),
        }))
    }

    async fn count_users(&self) -> AppResult<i64> {
        let row = sqlx::query("SELECT COUNT(*) as cnt FROM users")
            .fetch_one(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.get("cnt"))
    }

    async fn create_user(&self, u: &User) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO users (id, username, password_hash, role, totp_secret, totp_enabled, telegram_id, is_active, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&u.id)
        .bind(&u.username)
        .bind(&u.password_hash)
        .bind(&u.role)
        .bind(&u.totp_secret)
        .bind(if u.totp_enabled { 1 } else { 0 })
        .bind(u.telegram_id)
        .bind(if u.is_active { 1 } else { 0 })
        .bind(u.created_at)
        .bind(u.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_user_by_id(&self, id: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_user))
    }

    async fn get_user_by_username(&self, username: &str) -> AppResult<Option<User>> {
        let row = sqlx::query("SELECT * FROM users WHERE username = ?")
            .bind(username)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_user))
    }

    async fn get_user_by_telegram_id(&self, telegram_id: i64) -> AppResult<Option<User>> {
        let rows = sqlx::query("SELECT * FROM users WHERE telegram_id = ? ORDER BY created_at LIMIT 2")
            .bind(telegram_id).fetch_all(&self.pool).await.map_err(map_err)?;
        if rows.len() > 1 {
            return Err(AppError::Conflict("Telegram account is linked to more than one user; ask a super admin to resolve the duplicate".into()));
        }
        Ok(rows.first().map(row_to_user))
    }

    async fn list_users(&self) -> AppResult<Vec<User>> {
        let rows = sqlx::query("SELECT * FROM users ORDER BY created_at DESC")
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(row_to_user).collect())
    }

    async fn update_user(&self, u: &User, expected_updated_at: i64) -> AppResult<()> {
        let result = sqlx::query(
            "UPDATE users SET password_hash=?, role=?, totp_secret=?, totp_enabled=?, telegram_id=?, is_active=?, updated_at=? WHERE id=? AND updated_at=?",
        )
        .bind(&u.password_hash)
        .bind(&u.role)
        .bind(&u.totp_secret)
        .bind(if u.totp_enabled { 1 } else { 0 })
        .bind(u.telegram_id)
        .bind(if u.is_active { 1 } else { 0 })
        .bind(u.updated_at)
        .bind(&u.id)
        .bind(expected_updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        if result.rows_affected() != 1 {
            return Err(AppError::Conflict("Account changed; reload and retry".into()));
        }
        Ok(())
    }

    async fn delete_user(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM users WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn list_group_access_grants(&self, user_id: &str) -> AppResult<Vec<GroupAccessGrant>> {
        let rows = sqlx::query("SELECT group_id,user_id,granted_by,created_at FROM group_access_grants WHERE user_id=? ORDER BY group_id")
            .bind(user_id).fetch_all(&self.pool).await.map_err(map_err)?;
        Ok(rows.iter().map(|r| GroupAccessGrant { group_id: r.get("group_id"), user_id: r.get("user_id"), granted_by: r.get("granted_by"), created_at: r.get("created_at") }).collect())
    }
    async fn grant_group_access(&self, grant: &GroupAccessGrant) -> AppResult<()> {
        sqlx::query("INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES(?,?,?,?) ON CONFLICT(group_id,user_id) DO NOTHING")
            .bind(&grant.group_id).bind(&grant.user_id).bind(&grant.granted_by).bind(grant.created_at).execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }
    async fn revoke_group_access(&self, user_id: &str, group_id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM group_access_grants WHERE user_id=? AND group_id=?").bind(user_id).bind(group_id).execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }
    async fn set_group_access_audited(&self, grant: &GroupAccessGrant, enabled: bool, audit: &AuditLog) -> AppResult<()> {
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        if enabled {
            sqlx::query("INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES(?,?,?,?) ON CONFLICT(group_id,user_id) DO NOTHING")
                .bind(&grant.group_id).bind(&grant.user_id).bind(&grant.granted_by).bind(grant.created_at).execute(&mut *tx).await.map_err(map_err)?;
        } else {
            sqlx::query("DELETE FROM group_access_grants WHERE user_id=? AND group_id=?").bind(&grant.user_id).bind(&grant.group_id).execute(&mut *tx).await.map_err(map_err)?;
        }
        sqlx::query("INSERT INTO audit_logs(id,user_id,username,action,target_type,target_id,detail,created_at) VALUES(?,?,?,?,?,?,?,?)")
            .bind(&audit.id).bind(&audit.user_id).bind(&audit.username).bind(&audit.action).bind(&audit.target_type).bind(&audit.target_id).bind(&audit.detail).bind(audit.created_at).execute(&mut *tx).await.map_err(map_err)?;
        tx.commit().await.map_err(map_err)
    }

    async fn list_telegram_group_access_requests(&self) -> AppResult<Vec<TelegramGroupAccessRequest>> {
        let rows = sqlx::query("SELECT group_id,tg_chat_id,telegram_id,telegram_username,display_name,status,requested_at,reviewed_by,reviewed_at FROM telegram_group_access_requests WHERE status='pending' ORDER BY requested_at")
            .fetch_all(&self.pool).await.map_err(map_err)?;
        Ok(rows.iter().map(|r| TelegramGroupAccessRequest {
            group_id: r.get("group_id"), tg_chat_id: r.get("tg_chat_id"), telegram_id: r.get("telegram_id"),
            telegram_username: r.get("telegram_username"), display_name: r.get("display_name"), status: r.get("status"),
            requested_at: r.get("requested_at"), reviewed_by: r.get("reviewed_by"), reviewed_at: r.get("reviewed_at"),
        }).collect())
    }

    async fn upsert_telegram_group_access_request(&self, request: &TelegramGroupAccessRequest) -> AppResult<()> {
        sqlx::query("INSERT INTO telegram_group_access_requests(group_id,tg_chat_id,telegram_id,telegram_username,display_name,status,requested_at,reviewed_by,reviewed_at) VALUES(?,?,?,?,?,'pending',?,NULL,NULL) ON CONFLICT(group_id,telegram_id) DO UPDATE SET tg_chat_id=excluded.tg_chat_id,telegram_username=excluded.telegram_username,display_name=excluded.display_name,status='pending',requested_at=excluded.requested_at,reviewed_by=NULL,reviewed_at=NULL")
            .bind(&request.group_id).bind(request.tg_chat_id).bind(request.telegram_id).bind(&request.telegram_username).bind(&request.display_name).bind(request.requested_at)
            .execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }

    async fn review_telegram_group_access_request(
        &self, group_id: &str, telegram_id: i64, approved: bool, reviewer_id: &str,
        reviewed_at: i64, grant: Option<&GroupAccessGrant>, audit: &AuditLog,
    ) -> AppResult<bool> {
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        let pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM telegram_group_access_requests WHERE group_id=? AND telegram_id=? AND status='pending'")
            .bind(group_id).bind(telegram_id).fetch_one(&mut *tx).await.map_err(map_err)?;
        if pending == 0 { return Ok(false); }
        if approved {
            let grant = grant.ok_or_else(|| AppError::BadRequest("Approval requires a group-scoped grant".into()))?;
            if grant.group_id != group_id { return Err(AppError::BadRequest("Grant group does not match request".into())); }
            sqlx::query("INSERT INTO group_access_grants(group_id,user_id,granted_by,created_at) VALUES(?,?,?,?) ON CONFLICT(group_id,user_id) DO NOTHING")
                .bind(&grant.group_id).bind(&grant.user_id).bind(&grant.granted_by).bind(grant.created_at).execute(&mut *tx).await.map_err(map_err)?;
        }
        let status = if approved { "approved" } else { "rejected" };
        let changed = sqlx::query("UPDATE telegram_group_access_requests SET status=?,reviewed_by=?,reviewed_at=? WHERE group_id=? AND telegram_id=? AND status='pending'")
            .bind(status).bind(reviewer_id).bind(reviewed_at).bind(group_id).bind(telegram_id).execute(&mut *tx).await.map_err(map_err)?;
        if changed.rows_affected() != 1 { return Ok(false); }
        sqlx::query("INSERT INTO audit_logs(id,user_id,username,action,target_type,target_id,detail,created_at) VALUES(?,?,?,?,?,?,?,?)")
            .bind(&audit.id).bind(&audit.user_id).bind(&audit.username).bind(&audit.action).bind(&audit.target_type).bind(&audit.target_id).bind(&audit.detail).bind(audit.created_at)
            .execute(&mut *tx).await.map_err(map_err)?;
        tx.commit().await.map_err(map_err)?;
        Ok(true)
    }

    async fn create_bot(&self, b: &BotRecord) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO bots (id, owner_user_id, name, username, tg_bot_id, token_encrypted, webhook_secret, webhook_url, mode, is_active, last_error, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&b.id)
        .bind(&b.owner_user_id)
        .bind(&b.name)
        .bind(&b.username)
        .bind(b.tg_bot_id)
        .bind(&b.token_encrypted)
        .bind(&b.webhook_secret)
        .bind(&b.webhook_url)
        .bind(&b.mode)
        .bind(if b.is_active { 1 } else { 0 })
        .bind(&b.last_error)
        .bind(b.created_at)
        .bind(b.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_bot(&self, id: &str) -> AppResult<Option<BotRecord>> {
        let row = sqlx::query("SELECT * FROM bots WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_bot))
    }

    async fn list_bots(&self, owner_user_id: Option<&str>) -> AppResult<Vec<BotRecord>> {
        let rows = if let Some(owner) = owner_user_id {
            sqlx::query("SELECT * FROM bots WHERE EXISTS (SELECT 1 FROM groups g JOIN group_access_grants ga ON ga.group_id=g.id WHERE g.bot_id=bots.id AND ga.user_id = ?) ORDER BY created_at DESC")
                .bind(owner)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        } else {
            sqlx::query("SELECT * FROM bots ORDER BY created_at DESC")
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        };
        Ok(rows.iter().map(row_to_bot).collect())
    }

    async fn update_bot(&self, b: &BotRecord) -> AppResult<()> {
        sqlx::query(
            "UPDATE bots SET name=?, username=?, tg_bot_id=?, token_encrypted=?, webhook_url=?, mode=?, is_active=?, last_error=?, updated_at=? WHERE id=?",
        )
        .bind(&b.name)
        .bind(&b.username)
        .bind(b.tg_bot_id)
        .bind(&b.token_encrypted)
        .bind(&b.webhook_url)
        .bind(&b.mode)
        .bind(if b.is_active { 1 } else { 0 })
        .bind(&b.last_error)
        .bind(b.updated_at)
        .bind(&b.id)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn set_bot_identity_if_unchanged(&self, id: &str, token_encrypted: &str, expected_tg_bot_id: i64, tg_bot_id: i64, username: &str, now: i64) -> AppResult<bool> {
        let result = sqlx::query("UPDATE bots SET tg_bot_id=?, username=?, updated_at=CASE WHEN updated_at > ? THEN updated_at ELSE ? END WHERE id=? AND token_encrypted=? AND tg_bot_id=? AND NOT EXISTS (SELECT 1 FROM bots other WHERE other.tg_bot_id=? AND other.id<>?)")
            .bind(tg_bot_id).bind(username).bind(now).bind(now).bind(id).bind(token_encrypted)
            .bind(expected_tg_bot_id).bind(tg_bot_id).bind(id)
            .execute(&self.pool).await.map_err(map_err)?;
        Ok(result.rows_affected() == 1)
    }

    async fn delete_bot(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM bots WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn upsert_group(&self, g: &GroupRecord) -> AppResult<GroupRecord> {
        let settings_json = serde_json::to_string(&g.settings).unwrap_or_else(|_| "{}".into());
        sqlx::query(
            "INSERT INTO groups (id, bot_id, tg_chat_id, title, chat_type, is_forum, is_active, settings_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(bot_id, tg_chat_id) DO UPDATE SET title=excluded.title, chat_type=excluded.chat_type, is_forum=excluded.is_forum, updated_at=excluded.updated_at",
        )
        .bind(&g.id)
        .bind(&g.bot_id)
        .bind(g.tg_chat_id)
        .bind(&g.title)
        .bind(&g.chat_type)
        .bind(if g.is_forum { 1 } else { 0 })
        .bind(if g.is_active { 1 } else { 0 })
        .bind(&settings_json)
        .bind(g.created_at)
        .bind(g.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;

        self.get_group_by_chat(&g.bot_id, g.tg_chat_id)
            .await?
            .ok_or_else(|| AppError::Storage("upsert_group failed to reload".into()))
    }

    async fn set_group_membership(&self, bot_id: &str, tg_chat_id: i64, active: bool) -> AppResult<()> {
        sqlx::query("UPDATE groups SET is_active=?, updated_at=? WHERE bot_id=? AND tg_chat_id=?")
            .bind(i64::from(active)).bind(chrono::Utc::now().timestamp()).bind(bot_id).bind(tg_chat_id)
            .execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }

    async fn migrate_group_chat(&self, bot_id: &str, old_chat_id: i64, new_chat_id: i64, now: i64) -> AppResult<bool> {
        if old_chat_id >= 0 || new_chat_id >= 0 || old_chat_id == new_chat_id {
            return Err(AppError::BadRequest("Invalid Telegram group migration IDs".into()));
        }
        // One statement prevents overwriting a separate group and preserves all
        // records keyed by the group's stable internal ID. Old Telegram message
        // IDs are deliberately not rewritten as if they belonged to the new chat.
        let result = sqlx::query("UPDATE groups SET tg_chat_id=?, chat_type='supergroup', updated_at=? WHERE bot_id=? AND tg_chat_id=? AND NOT EXISTS (SELECT 1 FROM groups target WHERE target.bot_id=? AND target.tg_chat_id=?)")
            .bind(new_chat_id).bind(now).bind(bot_id).bind(old_chat_id).bind(bot_id).bind(new_chat_id)
            .execute(&self.pool).await.map_err(map_err)?;
        if result.rows_affected() == 1 { return Ok(true); }
        if self.get_group_by_chat(bot_id, old_chat_id).await?.is_some()
            && self.get_group_by_chat(bot_id, new_chat_id).await?.is_some() {
            return Err(AppError::Conflict("Target chat already belongs to another group; manual reconciliation is required".into()));
        }
        Ok(false)
    }

    async fn get_group(&self, id: &str) -> AppResult<Option<GroupRecord>> {
        let row = sqlx::query("SELECT * FROM groups WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_group))
    }

    async fn get_group_by_chat(&self, bot_id: &str, tg_chat_id: i64) -> AppResult<Option<GroupRecord>> {
        let row = sqlx::query("SELECT * FROM groups WHERE bot_id = ? AND tg_chat_id = ?")
            .bind(bot_id)
            .bind(tg_chat_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_group))
    }

    async fn list_groups(&self, bot_id: Option<&str>, owner_user_id: Option<&str>) -> AppResult<Vec<GroupRecord>> {
        let rows = match (bot_id, owner_user_id) {
            (Some(bid), Some(owner)) => {
                sqlx::query("SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE g.bot_id = ? AND EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=g.id AND ga.user_id = ?) ORDER BY g.updated_at DESC")
                    .bind(bid)
                    .bind(owner)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(map_err)?
            }
            (Some(bid), None) => {
                sqlx::query("SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE g.bot_id = ? ORDER BY g.updated_at DESC")
                    .bind(bid)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(map_err)?
            }
            (None, Some(owner)) => {
                sqlx::query(
                    "SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id WHERE EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=g.id AND ga.user_id = ?) ORDER BY g.updated_at DESC",
                )
                .bind(owner)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
            }
            (None, None) => sqlx::query("SELECT g.* FROM groups g INNER JOIN bots b ON g.bot_id = b.id ORDER BY g.updated_at DESC")
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?,
        };
        Ok(rows.iter().map(row_to_group).collect())
    }

    async fn list_bot_groups_page(&self, bot_id: &str, offset: i64, limit: i64) -> AppResult<Vec<GroupRecord>> {
        let rows = sqlx::query("SELECT * FROM groups WHERE bot_id=? AND is_active=1 AND COALESCE(json_extract(settings_json,'$.removed_from_management'),0)=0 ORDER BY id ASC LIMIT ? OFFSET ?")
            .bind(bot_id).bind(limit.clamp(1, 21)).bind(offset.max(0))
            .fetch_all(&self.pool).await.map_err(map_err)?;
        Ok(rows.iter().map(row_to_group).collect())
    }

    async fn set_group_removed(&self, bot_id: &str, group_id: &str, removed: bool) -> AppResult<bool> {
        let result = sqlx::query("UPDATE groups SET settings_json=json_set(settings_json,'$.removed_from_management',json(?)), updated_at=? WHERE id=? AND bot_id=? AND (?=0 OR chat_type='channel' OR is_active=0)")
            .bind(if removed { "true" } else { "false" }).bind(chrono::Utc::now().timestamp())
            .bind(group_id).bind(bot_id).bind(i64::from(removed)).execute(&self.pool).await.map_err(map_err)?;
        Ok(result.rows_affected() == 1)
    }

    async fn update_group_settings(&self, group_id: &str, settings: &GroupSettings) -> AppResult<()> {
        let settings_json = serde_json::to_string(settings).unwrap_or_else(|_| "{}".into());
        let result = sqlx::query("UPDATE groups SET settings_json = ?, updated_at = ? WHERE id = ? AND COALESCE(json_extract(settings_json,'$.removed_from_management'),0)=0")
            .bind(settings_json)
            .bind(chrono::Utc::now().timestamp())
            .bind(group_id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        if result.rows_affected() == 0 { return Err(AppError::Conflict("群组已移除或不存在".into())); }
        Ok(())
    }

    async fn set_group_bool_setting(&self, bot_id: &str, group_id: &str, key: &str, enabled: bool) -> AppResult<bool> {
        let path = match key {
            "verify_enabled" => "$.verify_enabled",
            "block_links" => "$.block_links",
            "block_forwards" => "$.block_forwards",
            "checkin_enabled" => "$.checkin_enabled",
            _ => return Err(AppError::BadRequest("不支持的群组设置".into())),
        };
        let result = sqlx::query("UPDATE groups SET settings_json=json_set(settings_json, ?, json(?)), updated_at=? WHERE id=? AND bot_id=? AND is_active=1 AND COALESCE(json_extract(settings_json,'$.removed_from_management'),0)=0")
            .bind(path).bind(if enabled { "true" } else { "false" })
            .bind(chrono::Utc::now().timestamp()).bind(group_id).bind(bot_id)
            .execute(&self.pool).await.map_err(map_err)?;
        Ok(result.rows_affected() == 1)
    }

    async fn upsert_member(&self, m: &GroupMember) -> AppResult<GroupMember> {
        sqlx::query(
            "INSERT INTO group_members (id, group_id, tg_user_id, username, first_name, last_name, points, total_checkins, checkin_streak, last_checkin_date, warns_count, is_whitelisted, is_banned, is_muted, message_count, last_points_msg_at, daily_msg_points, daily_msg_points_date, invited_by_tg_id, custom_tag_ids_json, joined_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(group_id, tg_user_id) DO UPDATE SET username=excluded.username, first_name=excluded.first_name, last_name=excluded.last_name, updated_at=excluded.updated_at",
        )
        .bind(&m.id)
        .bind(&m.group_id)
        .bind(m.tg_user_id)
        .bind(&m.username)
        .bind(&m.first_name)
        .bind(&m.last_name)
        // A new profile must never create unjournaled points.
        .bind(0_i64)
        .bind(m.total_checkins)
        .bind(m.checkin_streak)
        .bind(&m.last_checkin_date)
        .bind(m.warns_count)
        .bind(if m.is_whitelisted { 1 } else { 0 })
        .bind(if m.is_banned { 1 } else { 0 })
        .bind(if m.is_muted { 1 } else { 0 })
        .bind(m.message_count)
        .bind(m.last_points_msg_at)
        .bind(m.daily_msg_points)
        .bind(&m.daily_msg_points_date)
        .bind(m.invited_by_tg_id)
        .bind(serde_json::to_string(&m.custom_tag_ids).unwrap_or_else(|_| "[]".into()))
        .bind(m.joined_at)
        .bind(m.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;

        self.get_member(&m.group_id, m.tg_user_id)
            .await?
            .ok_or_else(|| AppError::Storage("upsert_member reload failed".into()))
    }

    async fn get_member(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<GroupMember>> {
        let row = sqlx::query("SELECT * FROM group_members WHERE group_id = ? AND tg_user_id = ?")
            .bind(group_id)
            .bind(tg_user_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_member))
    }

    async fn list_members(&self, group_id: &str, search: Option<&str>, limit: i64, offset: i64) -> AppResult<Vec<GroupMember>> {
        let rows = if let Some(s) = search.filter(|v| !v.trim().is_empty()) {
            let pat = format!("%{}%", s.trim());
            sqlx::query(
                "SELECT * FROM group_members WHERE group_id = ? AND (username LIKE ? OR first_name LIKE ? OR CAST(tg_user_id AS TEXT) LIKE ?) ORDER BY points DESC LIMIT ? OFFSET ?",
            )
            .bind(group_id)
            .bind(&pat)
            .bind(&pat)
            .bind(&pat)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?
        } else {
            sqlx::query("SELECT * FROM group_members WHERE group_id = ? ORDER BY points DESC LIMIT ? OFFSET ?")
                .bind(group_id)
                .bind(limit)
                .bind(offset)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        };
        Ok(rows.iter().map(row_to_member).collect())
    }

    async fn top_members(&self, group_id: &str, limit: i64) -> AppResult<Vec<GroupMember>> {
        let rows = sqlx::query("SELECT * FROM group_members WHERE group_id = ? ORDER BY points DESC LIMIT ?")
            .bind(group_id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(row_to_member).collect())
    }

    async fn top_checkin_streak_members(&self, group_id: &str, limit: i64, offset: i64) -> AppResult<(Vec<GroupMember>, i64)> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM group_members WHERE group_id = ? AND checkin_streak > 0",
        )
        .bind(group_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_err)?;

        let rows = sqlx::query(
            "SELECT * FROM group_members WHERE group_id = ? AND checkin_streak > 0 ORDER BY checkin_streak DESC, total_checkins DESC, points DESC LIMIT ? OFFSET ?",
        )
        .bind(group_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        Ok((rows.iter().map(row_to_member).collect(), total))
    }

    async fn add_checkin_record(&self, rec: &CheckinRecord) -> AppResult<bool> {
        let res = sqlx::query(
            "INSERT OR IGNORE INTO checkin_records (id, group_id, tg_user_id, checkin_date, is_makeup, points_earned, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&rec.id)
        .bind(&rec.group_id)
        .bind(rec.tg_user_id)
        .bind(&rec.checkin_date)
        .bind(if rec.is_makeup { 1 } else { 0 })
        .bind(rec.points_earned)
        .bind(rec.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(res.rows_affected() > 0)
    }

    async fn list_checkin_records_by_prefix(&self, group_id: &str, tg_user_id: i64, ym_prefix: &str) -> AppResult<Vec<CheckinRecord>> {
        let pat = format!("{ym_prefix}%");
        let rows = sqlx::query(
            "SELECT * FROM checkin_records WHERE group_id = ? AND tg_user_id = ? AND checkin_date LIKE ? ORDER BY checkin_date ASC",
        )
        .bind(group_id)
        .bind(tg_user_id)
        .bind(pat)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| CheckinRecord {
                id: r.get("id"),
                group_id: r.get("group_id"),
                tg_user_id: r.get("tg_user_id"),
                checkin_date: r.get("checkin_date"),
                is_makeup: r.get::<i64, _>("is_makeup") != 0,
                points_earned: r.get("points_earned"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn list_recent_checkin_dates(&self, group_id: &str, tg_user_id: i64, limit: i64) -> AppResult<Vec<String>> {
        let rows = sqlx::query(
            "SELECT checkin_date FROM checkin_records WHERE group_id = ? AND tg_user_id = ? ORDER BY checkin_date DESC LIMIT ?",
        )
        .bind(group_id)
        .bind(tg_user_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(rows.iter().map(|r| r.get("checkin_date")).collect())
    }

    async fn update_member(&self, m: &GroupMember) -> AppResult<()> {
        sqlx::query(
            "UPDATE group_members SET username=?, first_name=?, last_name=?, warns_count=?, is_whitelisted=?, is_banned=?, is_muted=?, custom_tag_ids_json=?, updated_at=? WHERE group_id=? AND tg_user_id=?",
        )
        .bind(&m.username)
        .bind(&m.first_name)
        .bind(&m.last_name)
        .bind(m.warns_count)
        .bind(if m.is_whitelisted { 1 } else { 0 })
        .bind(if m.is_banned { 1 } else { 0 })
        .bind(if m.is_muted { 1 } else { 0 })
        .bind(serde_json::to_string(&m.custom_tag_ids).unwrap_or_else(|_| "[]".into()))
        .bind(m.updated_at)
        .bind(&m.group_id)
        .bind(m.tg_user_id)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn set_member_custom_tag_ids(&self, group_id: &str, tg_user_id: i64, tag_ids: &[String]) -> AppResult<()> {
        let json = serde_json::to_string(tag_ids).map_err(|e| AppError::Storage(e.to_string()))?;
        let result = sqlx::query("UPDATE group_members SET custom_tag_ids_json=?, updated_at=? WHERE group_id=? AND tg_user_id=?")
            .bind(json).bind(chrono::Utc::now().timestamp()).bind(group_id).bind(tg_user_id)
            .execute(&self.pool).await.map_err(map_err)?;
        if result.rows_affected() == 0 { return Err(AppError::NotFound("群成员档案不存在".into())); }
        Ok(())
    }

    async fn create_verification(&self, v: &PendingVerification) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO pending_verifications (id, bot_id, group_id, tg_chat_id, tg_user_id, verify_msg_id, challenge_type, expected_answer, attempts, max_attempts, expires_at, status, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&v.id)
        .bind(&v.bot_id)
        .bind(&v.group_id)
        .bind(v.tg_chat_id)
        .bind(v.tg_user_id)
        .bind(v.verify_msg_id)
        .bind(&v.challenge_type)
        .bind(&v.expected_answer)
        .bind(v.attempts)
        .bind(v.max_attempts)
        .bind(v.expires_at)
        .bind(&v.status)
        .bind(v.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_pending_verification(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<PendingVerification>> {
        let row = sqlx::query(
            "SELECT * FROM pending_verifications WHERE group_id = ? AND tg_user_id = ? AND status = 'pending' ORDER BY created_at DESC LIMIT 1",
        )
        .bind(group_id)
        .bind(tg_user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_verification))
    }

    async fn get_verification_by_id(&self, id: &str) -> AppResult<Option<PendingVerification>> {
        let row = sqlx::query("SELECT * FROM pending_verifications WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_verification))
    }

    async fn update_verification(&self, v: &PendingVerification) -> AppResult<()> {
        sqlx::query("UPDATE pending_verifications SET attempts=?, status=? WHERE id=?")
            .bind(v.attempts)
            .bind(&v.status)
            .bind(&v.id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn create_filter_rule(&self, r: &FilterRule) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO filter_rules (id, group_id, name, pattern, is_regex, action, mute_seconds, reply_text, is_active, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&r.id)
        .bind(&r.group_id)
        .bind(&r.name)
        .bind(&r.pattern)
        .bind(if r.is_regex { 1 } else { 0 })
        .bind(&r.action)
        .bind(r.mute_seconds)
        .bind(&r.reply_text)
        .bind(if r.is_active { 1 } else { 0 })
        .bind(r.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn list_filter_rules(&self, group_id: &str) -> AppResult<Vec<FilterRule>> {
        let rows = sqlx::query("SELECT * FROM filter_rules WHERE group_id = ? ORDER BY created_at DESC")
            .bind(group_id)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| FilterRule {
                id: r.get("id"),
                group_id: r.get("group_id"),
                name: r.get("name"),
                pattern: r.get("pattern"),
                is_regex: r.get::<i64, _>("is_regex") != 0,
                action: r.get("action"),
                mute_seconds: r.get("mute_seconds"),
                reply_text: r.get("reply_text"),
                is_active: r.get::<i64, _>("is_active") != 0,
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn delete_filter_rule(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM filter_rules WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn add_warn_record(&self, group_id: &str, tg_user_id: i64, reason: &str, operator: &str, now: i64) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO member_warns (id, group_id, tg_user_id, reason, operator_name, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(group_id)
        .bind(tg_user_id)
        .bind(reason)
        .bind(operator)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn create_auto_reply(&self, r: &AutoReplyRule) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO auto_reply_rules (id, group_id, keyword, match_type, reply_text, delete_trigger, delete_after_secs, cooldown_secs, priority, is_active, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&r.id)
        .bind(&r.group_id)
        .bind(&r.keyword)
        .bind(&r.match_type)
        .bind(&r.reply_text)
        .bind(if r.delete_trigger { 1 } else { 0 })
        .bind(r.delete_after_secs)
        .bind(r.cooldown_secs)
        .bind(r.priority)
        .bind(if r.is_active { 1 } else { 0 })
        .bind(r.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn list_auto_replies(&self, group_id: &str) -> AppResult<Vec<AutoReplyRule>> {
        let rows = sqlx::query(
            "SELECT * FROM auto_reply_rules WHERE group_id = ? ORDER BY priority DESC, created_at DESC",
        )
        .bind(group_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| AutoReplyRule {
                id: r.get("id"),
                group_id: r.get("group_id"),
                keyword: r.get("keyword"),
                match_type: r.get("match_type"),
                reply_text: r.get("reply_text"),
                delete_trigger: r.get::<i64, _>("delete_trigger") != 0,
                delete_after_secs: r.get("delete_after_secs"),
                cooldown_secs: r.get("cooldown_secs"),
                priority: r.get("priority"),
                is_active: r.get::<i64, _>("is_active") != 0,
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn update_auto_reply(&self, r: &AutoReplyRule) -> AppResult<()> {
        sqlx::query(
            "UPDATE auto_reply_rules SET keyword = ?, match_type = ?, reply_text = ?, delete_trigger = ?, delete_after_secs = ?, priority = ? WHERE id = ? AND group_id = ?",
        )
        .bind(&r.keyword)
        .bind(&r.match_type)
        .bind(&r.reply_text)
        .bind(if r.delete_trigger { 1 } else { 0 })
        .bind(r.delete_after_secs)
        .bind(r.priority)
        .bind(&r.id)
        .bind(&r.group_id)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn delete_auto_reply(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM auto_reply_rules WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn add_report_log(&self, log: &ReportLog) -> AppResult<i64> {
        sqlx::query(
            "INSERT OR IGNORE INTO report_logs (id, group_id, tg_chat_id, target_msg_id, target_user_id, reporter_user_id, reason, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&log.id)
        .bind(&log.group_id)
        .bind(log.tg_chat_id)
        .bind(log.target_msg_id)
        .bind(log.target_user_id)
        .bind(log.reporter_user_id)
        .bind(&log.reason)
        .bind(&log.status)
        .bind(log.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;

        let cnt: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM report_logs WHERE group_id = ? AND target_msg_id = ?",
        )
        .bind(&log.group_id)
        .bind(log.target_msg_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(cnt)
    }

    async fn transfer_points_atomic(&self, group_id: &str, old_id: i64, new_id: i64, fee_percent: i64, operator_id: &str, operator: &str, request_id: &str, now: i64) -> AppResult<(i64, i64)> {
        crate::points_transfer::transfer_points(&self.pool, group_id, old_id, new_id, fee_percent, operator_id, operator, request_id, now).await
    }

    async fn atomic_adjust_points(&self, e: &PointsLedger) -> AppResult<i64> {
        let mut tx = self.pool.begin().await.map_err(map_err)?;

        // This first write serializes contenders before any read in a deferred
        // SQLite transaction. Existing members keep their profile unchanged.
        sqlx::query("INSERT INTO group_members (id, group_id, tg_user_id, joined_at, updated_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT(group_id, tg_user_id) DO NOTHING")
            .bind(Uuid::new_v4().to_string())
            .bind(&e.group_id)
            .bind(e.tg_user_id)
            .bind(e.created_at)
            .bind(e.created_at)
            .execute(&mut *tx)
            .await
            .map_err(map_err)?;

        if let Some(row) = sqlx::query("SELECT group_id, tg_user_id, delta, balance_after, source, remark FROM points_ledger WHERE id = ?")
            .bind(&e.id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_err)?
        {
            let same = row.get::<String, _>("group_id") == e.group_id
                && row.get::<i64, _>("tg_user_id") == e.tg_user_id
                && row.get::<i64, _>("delta") == e.delta
                && row.get::<String, _>("source") == e.source
                && row.get::<String, _>("remark") == e.remark;
            if !same {
                return Err(AppError::Conflict("Points operation ID already belongs to a different operation".into()));
            }
            let balance = row.get::<i64, _>("balance_after");
            tx.commit().await.map_err(map_err)?;
            return Ok(balance);
        }

        // SQLite promotes overflowing integer addition to REAL; reject it
        // rather than silently losing precision or creating a negative balance.
        let balance: Option<i64> = sqlx::query_scalar(
            "UPDATE group_members SET points = points + ?, updated_at = ? WHERE group_id = ? AND tg_user_id = ? AND points >= 0 AND typeof(points + ?) = 'integer' AND points + ? >= 0 RETURNING points",
        )
        .bind(e.delta)
        .bind(e.created_at)
        .bind(&e.group_id)
        .bind(e.tg_user_id)
        .bind(e.delta)
        .bind(e.delta)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_err)?;
        let balance = balance.ok_or_else(|| AppError::BadRequest("积分不足或积分数值超出范围".into()))?;

        sqlx::query("INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&e.id)
            .bind(&e.group_id)
            .bind(e.tg_user_id)
            .bind(e.delta)
            .bind(balance)
            .bind(&e.source)
            .bind(&e.remark)
            .bind(e.created_at)
            .execute(&mut *tx)
            .await
            .map_err(map_err)?;
        tx.commit().await.map_err(map_err)?;
        Ok(balance)
    }

    async fn atomic_charge_message(&self, e: &PointsLedger) -> AppResult<Option<i64>> {
        if e.delta >= 0 { return Err(AppError::BadRequest("无效的发言扣分".into())); }
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        // The first write serializes SQLite contenders, including retries.
        let inserted = sqlx::query("INSERT INTO points_message_events (id, group_id, tg_user_id, created_at) VALUES (?, ?, ?, ?) ON CONFLICT(id) DO NOTHING")
            .bind(&e.id).bind(&e.group_id).bind(e.tg_user_id).bind(e.created_at)
            .execute(&mut *tx).await.map_err(map_err)?.rows_affected();
        let row = sqlx::query("SELECT points FROM group_members WHERE group_id = ? AND tg_user_id = ?")
            .bind(&e.group_id).bind(e.tg_user_id).fetch_optional(&mut *tx).await.map_err(map_err)?
            .ok_or_else(|| AppError::NotFound("群成员不存在".into()))?;
        let balance: i64 = row.get("points");
        if balance < 0 { return Err(AppError::Conflict("积分记录异常，需要人工对账".into())); }
        if inserted == 0 {
            let event = sqlx::query("SELECT group_id, tg_user_id FROM points_message_events WHERE id = ?")
                .bind(&e.id).fetch_one(&mut *tx).await.map_err(map_err)?;
            if event.get::<String, _>("group_id") != e.group_id || event.get::<i64, _>("tg_user_id") != e.tg_user_id {
                return Err(AppError::Conflict("消息操作 ID 冲突".into()));
            }
            let debited: bool = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM points_ledger WHERE id = ?")
                .bind(&e.id).fetch_one(&mut *tx).await.map_err(map_err)? != 0;
            tx.commit().await.map_err(map_err)?;
            return Ok(if debited { Some(balance) } else { None });
        }
        let new_balance = balance.checked_add(e.delta).filter(|v| *v >= 0);
        let Some(new_balance) = new_balance else {
            tx.commit().await.map_err(map_err)?;
            return Ok(None);
        };
        sqlx::query("UPDATE group_members SET points = ?, updated_at = ? WHERE group_id = ? AND tg_user_id = ?")
            .bind(new_balance).bind(e.created_at).bind(&e.group_id).bind(e.tg_user_id)
            .execute(&mut *tx).await.map_err(map_err)?;
        sqlx::query("INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&e.id).bind(&e.group_id).bind(e.tg_user_id).bind(e.delta).bind(new_balance)
            .bind(&e.source).bind(&e.remark).bind(e.created_at).execute(&mut *tx).await.map_err(map_err)?;
        tx.commit().await.map_err(map_err)?;
        Ok(Some(new_balance))
    }

    async fn atomic_award_checkin(
        &self, rec: &CheckinRecord, today: &str, yesterday: &str,
        streak_bonus: i64, max_streak_bonus: i64,
    ) -> AppResult<Option<(GroupMember, i64)>> {
        if rec.points_earned < 0 || (!rec.is_makeup && rec.checkin_date != today) {
            return Err(AppError::BadRequest("无效签到奖励或日期".into()));
        }
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        sqlx::query("INSERT INTO group_members (id, group_id, tg_user_id, joined_at, updated_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT(group_id, tg_user_id) DO NOTHING")
            .bind(Uuid::new_v4().to_string()).bind(&rec.group_id).bind(rec.tg_user_id)
            .bind(rec.created_at).bind(rec.created_at).execute(&mut *tx).await.map_err(map_err)?;
        let row = sqlx::query("SELECT * FROM group_members WHERE group_id = ? AND tg_user_id = ?")
            .bind(&rec.group_id).bind(rec.tg_user_id).fetch_one(&mut *tx).await.map_err(map_err)?;
        let mut member = row_to_member(&row);
        if member.points < 0 {
            return Err(AppError::Conflict("积分余额异常，需要人工对账".into()));
        }
        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checkin_records WHERE group_id = ? AND tg_user_id = ? AND checkin_date = ?")
            .bind(&rec.group_id).bind(rec.tg_user_id).bind(&rec.checkin_date)
            .fetch_one(&mut *tx).await.map_err(map_err)?;
        if exists > 0 || (!rec.is_makeup && member.last_checkin_date == today) {
            tx.commit().await.map_err(map_err)?;
            return Ok(None);
        }
        let normal_streak = if member.last_checkin_date == yesterday {
            member.checkin_streak.checked_add(1).ok_or_else(|| AppError::BadRequest("签到次数超出范围".into()))?
        } else { 1 };
        let bonus = if rec.is_makeup { 0 } else {
            normal_streak.saturating_sub(1).saturating_mul(streak_bonus.max(0)).min(max_streak_bonus.max(0))
        };
        let earned = rec.points_earned.checked_add(bonus).ok_or_else(|| AppError::BadRequest("签到奖励超出范围".into()))?;
        member.points = member.points.checked_add(earned).ok_or_else(|| AppError::BadRequest("积分超出范围".into()))?;
        member.total_checkins = member.total_checkins.checked_add(1).ok_or_else(|| AppError::BadRequest("签到次数超出范围".into()))?;
        sqlx::query("INSERT INTO checkin_records (id, group_id, tg_user_id, checkin_date, is_makeup, points_earned, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(&rec.id).bind(&rec.group_id).bind(rec.tg_user_id).bind(&rec.checkin_date)
            .bind(if rec.is_makeup { 1_i64 } else { 0_i64 }).bind(earned).bind(rec.created_at)
            .execute(&mut *tx).await.map_err(map_err)?;
        if rec.is_makeup {
            let dates: Vec<String> = sqlx::query_scalar("SELECT checkin_date FROM checkin_records WHERE group_id = ? AND tg_user_id = ? ORDER BY checkin_date DESC LIMIT 365")
                .bind(&rec.group_id).bind(rec.tg_user_id).fetch_all(&mut *tx).await.map_err(map_err)?;
            member.checkin_streak = member.checkin_streak.max(tagebot_core::engine::points::recompute_streak(&dates, today));
        } else {
            member.checkin_streak = normal_streak;
            member.last_checkin_date = today.to_string();
        }
        member.updated_at = rec.created_at;
        sqlx::query("UPDATE group_members SET points = ?, total_checkins = ?, checkin_streak = ?, last_checkin_date = ?, updated_at = ? WHERE group_id = ? AND tg_user_id = ?")
            .bind(member.points).bind(member.total_checkins).bind(member.checkin_streak).bind(&member.last_checkin_date)
            .bind(rec.created_at).bind(&rec.group_id).bind(rec.tg_user_id).execute(&mut *tx).await.map_err(map_err)?;
        let (source, remark) = if rec.is_makeup {
            ("checkin_makeup", format!("补签 {}", rec.checkin_date))
        } else { ("checkin", format!("每日签到（连续 {} 天）", member.checkin_streak)) };
        sqlx::query("INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&rec.id).bind(&rec.group_id).bind(rec.tg_user_id).bind(earned).bind(member.points)
            .bind(source).bind(remark).bind(rec.created_at).execute(&mut *tx).await.map_err(map_err)?;
        tx.commit().await.map_err(map_err)?;
        Ok(Some((member, earned)))
    }

    async fn atomic_award_message_points(
        &self, entry: &PointsLedger, local_day: &str, cooldown_secs: i64, daily_cap: i64,
    ) -> AppResult<GroupMember> {
        if entry.delta < 0 { return Err(AppError::BadRequest("无效的发言奖励".into())); }
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        sqlx::query("INSERT INTO group_members (id, group_id, tg_user_id, joined_at, updated_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT(group_id, tg_user_id) DO NOTHING")
            .bind(Uuid::new_v4().to_string()).bind(&entry.group_id).bind(entry.tg_user_id)
            .bind(entry.created_at).bind(entry.created_at).execute(&mut *tx).await.map_err(map_err)?;
        let inserted = sqlx::query("INSERT INTO points_message_events (id, group_id, tg_user_id, created_at) VALUES (?, ?, ?, ?) ON CONFLICT(id) DO NOTHING")
            .bind(&entry.id).bind(&entry.group_id).bind(entry.tg_user_id).bind(entry.created_at)
            .execute(&mut *tx).await.map_err(map_err)?.rows_affected();
        let row = sqlx::query("SELECT * FROM group_members WHERE group_id = ? AND tg_user_id = ?")
            .bind(&entry.group_id).bind(entry.tg_user_id).fetch_one(&mut *tx).await.map_err(map_err)?;
        let mut member = row_to_member(&row);
        if member.points < 0 || member.daily_msg_points < 0 {
            return Err(AppError::Conflict("积分或每日奖励记录异常，需要人工对账".into()));
        }
        if inserted == 0 {
            let row = sqlx::query("SELECT group_id, tg_user_id FROM points_message_events WHERE id = ?")
                .bind(&entry.id).fetch_one(&mut *tx).await.map_err(map_err)?;
            if row.get::<String, _>("group_id") != entry.group_id || row.get::<i64, _>("tg_user_id") != entry.tg_user_id {
                return Err(AppError::Conflict("消息操作 ID 冲突".into()));
            }
            tx.commit().await.map_err(map_err)?;
            return Ok(member);
        }
        member.message_count = member.message_count.checked_add(1).ok_or_else(|| AppError::BadRequest("发言次数超出范围".into()))?;
        let mut award = 0_i64;
        if entry.delta > 0 {
            if member.daily_msg_points_date != local_day {
                member.daily_msg_points = 0;
                member.daily_msg_points_date = local_day.to_string();
            }
            if entry.created_at.saturating_sub(member.last_points_msg_at) >= cooldown_secs.max(0)
                && member.daily_msg_points < daily_cap.max(0) {
                award = entry.delta.min(daily_cap.max(0) - member.daily_msg_points);
                member.points = member.points.checked_add(award).ok_or_else(|| AppError::BadRequest("积分超出范围".into()))?;
                member.daily_msg_points = member.daily_msg_points.checked_add(award).ok_or_else(|| AppError::BadRequest("每日积分超出范围".into()))?;
                member.last_points_msg_at = entry.created_at;
            }
        }
        member.updated_at = entry.created_at;
        sqlx::query("UPDATE group_members SET points = ?, message_count = ?, last_points_msg_at = ?, daily_msg_points = ?, daily_msg_points_date = ?, updated_at = ? WHERE group_id = ? AND tg_user_id = ?")
            .bind(member.points).bind(member.message_count).bind(member.last_points_msg_at).bind(member.daily_msg_points)
            .bind(&member.daily_msg_points_date).bind(entry.created_at).bind(&entry.group_id).bind(entry.tg_user_id)
            .execute(&mut *tx).await.map_err(map_err)?;
        if award > 0 {
            sqlx::query("INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(&entry.id).bind(&entry.group_id).bind(entry.tg_user_id).bind(award).bind(member.points)
                .bind(&entry.source).bind(&entry.remark).bind(entry.created_at).execute(&mut *tx).await.map_err(map_err)?;
        }
        tx.commit().await.map_err(map_err)?;
        Ok(member)
    }

    async fn add_points_ledger(&self, e: &PointsLedger) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO points_ledger (id, group_id, tg_user_id, delta, balance_after, source, remark, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&e.id)
        .bind(&e.group_id)
        .bind(e.tg_user_id)
        .bind(e.delta)
        .bind(e.balance_after)
        .bind(&e.source)
        .bind(&e.remark)
        .bind(e.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn list_points_ledger(&self, group_id: &str, tg_user_id: Option<i64>, limit: i64) -> AppResult<Vec<PointsLedgerRecord>> {
        let rows = if let Some(uid) = tg_user_id {
            sqlx::query("SELECT l.*, COALESCE(m.username, '') AS username, COALESCE(m.first_name, '') AS first_name, COALESCE(m.last_name, '') AS last_name FROM points_ledger l LEFT JOIN group_members m ON m.group_id = l.group_id AND m.tg_user_id = l.tg_user_id WHERE l.group_id = ? AND l.tg_user_id = ? ORDER BY l.created_at DESC LIMIT ?")
                .bind(group_id)
                .bind(uid)
                .bind(limit)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        } else {
            sqlx::query("SELECT l.*, COALESCE(m.username, '') AS username, COALESCE(m.first_name, '') AS first_name, COALESCE(m.last_name, '') AS last_name FROM points_ledger l LEFT JOIN group_members m ON m.group_id = l.group_id AND m.tg_user_id = l.tg_user_id WHERE l.group_id = ? ORDER BY l.created_at DESC LIMIT ?")
                .bind(group_id)
                .bind(limit)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        };
        Ok(rows
            .iter()
            .map(|r| PointsLedgerRecord {
                id: r.get("id"),
                group_id: r.get("group_id"),
                tg_user_id: r.get("tg_user_id"),
                delta: r.get("delta"),
                balance_after: r.get("balance_after"),
                source: r.get("source"),
                remark: r.get("remark"),
                created_at: r.get("created_at"),
                username: r.get("username"),
                first_name: r.get("first_name"),
                last_name: r.get("last_name"),
            })
            .collect())
    }

    async fn upsert_referral(&self, r: &ReferralLog) -> AppResult<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO referral_logs (id, group_id, referrer_tg_id, invitee_tg_id, reward_points, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&r.id)
        .bind(&r.group_id)
        .bind(r.referrer_tg_id)
        .bind(r.invitee_tg_id)
        .bind(r.reward_points)
        .bind(&r.status)
        .bind(r.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_pending_referral(&self, group_id: &str, invitee_tg_id: i64) -> AppResult<Option<ReferralLog>> {
        let row = sqlx::query(
            "SELECT * FROM referral_logs WHERE group_id = ? AND invitee_tg_id = ? AND status = 'pending' LIMIT 1",
        )
        .bind(group_id)
        .bind(invitee_tg_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(row.map(|r| ReferralLog {
            id: r.get("id"),
            group_id: r.get("group_id"),
            referrer_tg_id: r.get("referrer_tg_id"),
            invitee_tg_id: r.get("invitee_tg_id"),
            reward_points: r.get("reward_points"),
            status: r.get("status"),
            created_at: r.get("created_at"),
        }))
    }

    async fn mark_referral_rewarded(&self, id: &str, reward_points: i64) -> AppResult<()> {
        sqlx::query("UPDATE referral_logs SET status='rewarded', reward_points=? WHERE id=?")
            .bind(reward_points)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn redeem_mall_atomic(&self, bot_id: &str, request_key: &str, item_id: &str, user_id: i64, display_name: &str, now: i64) -> AppResult<MallRedeemOutcome> {
        crate::mall_accounting::redeem_mall_atomic(&self.pool, bot_id, request_key, item_id, user_id, display_name, now).await
    }

    async fn mark_mall_redemption_used_atomic(&self, id: &str, operator: &str, now: i64) -> AppResult<bool> {
        crate::mall_accounting::mark_mall_redemption_used(&self.pool, id, operator, now).await
    }

    async fn list_user_redemptions(&self, bot_id: &str, user_id: i64, limit: i64) -> AppResult<Vec<MallRedemption>> {
        crate::mall_accounting::list_user_redemptions(&self.pool, bot_id, user_id, limit).await
    }

    async fn mark_mall_delivery(&self, request_key: &str, delivered: bool, now: i64) -> AppResult<()> {
        crate::mall_accounting::mark_mall_delivery(&self.pool, request_key, delivered, now).await
    }

    async fn mark_user_redemptions_delivered(&self, bot_id: &str, user_id: i64, redemption_ids: &[String], now: i64) -> AppResult<()> {
        crate::mall_accounting::mark_user_redemptions_delivered(&self.pool, bot_id, user_id, redemption_ids, now).await
    }

    async fn create_mall_item(&self, item: &MallItem) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO mall_items (id, group_id, title, description, cost_points, stock, is_active, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&item.id)
        .bind(&item.group_id)
        .bind(&item.title)
        .bind(&item.description)
        .bind(item.cost_points)
        .bind(item.stock)
        .bind(if item.is_active { 1 } else { 0 })
        .bind(item.created_at)
        .bind(item.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_mall_item(&self, id: &str) -> AppResult<Option<MallItem>> {
        let row = sqlx::query("SELECT * FROM mall_items WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_mall_item))
    }

    async fn list_mall_items(&self, group_id: &str, active_only: bool) -> AppResult<Vec<MallItem>> {
        let rows = if active_only {
            sqlx::query("SELECT * FROM mall_items WHERE group_id = ? AND is_active = 1 ORDER BY created_at DESC")
                .bind(group_id)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        } else {
            sqlx::query("SELECT * FROM mall_items WHERE group_id = ? ORDER BY created_at DESC")
                .bind(group_id)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        };
        Ok(rows.iter().map(row_to_mall_item).collect())
    }

    async fn update_mall_item(&self, item: &MallItem, expected: &MallItem) -> AppResult<()> {
        let result = sqlx::query("UPDATE mall_items SET title=?, description=?, cost_points=?, stock=?, is_active=?, updated_at=? WHERE id=? AND group_id=? AND title=? AND description=? AND cost_points=? AND stock=? AND is_active=? AND updated_at=?")
            .bind(&item.title)
            .bind(&item.description)
            .bind(item.cost_points)
            .bind(item.stock)
            .bind(if item.is_active { 1 } else { 0 })
            .bind(item.updated_at)
            .bind(&item.id)
            .bind(&expected.group_id)
            .bind(&expected.title)
            .bind(&expected.description)
            .bind(expected.cost_points)
            .bind(expected.stock)
            .bind(if expected.is_active { 1 } else { 0 })
            .bind(expected.updated_at)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        if result.rows_affected() != 1 {
            return Err(AppError::Conflict("商品已变更，请刷新后重试".into()));
        }
        Ok(())
    }

    async fn delete_mall_item(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM mall_items WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn create_redemption(&self, r: &MallRedemption) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO mall_redemptions (id, item_id, item_title, group_id, tg_user_id, display_name, cost_points, redeem_code, status, used_by, used_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&r.id)
        .bind(&r.item_id)
        .bind(&r.item_title)
        .bind(&r.group_id)
        .bind(r.tg_user_id)
        .bind(&r.display_name)
        .bind(r.cost_points)
        .bind(&r.redeem_code)
        .bind(&r.status)
        .bind(&r.used_by)
        .bind(r.used_at)
        .bind(r.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_redemption_by_code(&self, code: &str) -> AppResult<Option<MallRedemption>> {
        let row = sqlx::query("SELECT * FROM mall_redemptions WHERE redeem_code = ?")
            .bind(code)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(row_to_redemption))
    }

    async fn list_redemptions(&self, group_id: &str, limit: i64) -> AppResult<Vec<MallRedemption>> {
        let rows = sqlx::query("SELECT * FROM mall_redemptions WHERE group_id = ? ORDER BY created_at DESC LIMIT ?")
            .bind(group_id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(row_to_redemption).collect())
    }

    async fn mark_redemption_used(&self, id: &str, used_by: &str, used_at: i64) -> AppResult<()> {
        sqlx::query("UPDATE mall_redemptions SET status='used', used_by=?, used_at=? WHERE id=?")
            .bind(used_by)
            .bind(used_at)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn add_mall_cdkeys(&self, keys: &[MallCdKey]) -> AppResult<usize> {
        let mut inserted = 0usize;
        for k in keys {
            let res = sqlx::query(
                "INSERT INTO mall_cdkeys (id, item_id, group_id, code, status, claimed_by_tg_id, claimed_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&k.id)
            .bind(&k.item_id)
            .bind(&k.group_id)
            .bind(&k.code)
            .bind(&k.status)
            .bind(k.claimed_by_tg_id)
            .bind(k.claimed_at)
            .bind(k.created_at)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
            inserted += res.rows_affected() as usize;
        }
        Ok(inserted)
    }

    async fn claim_available_cdkey(&self, item_id: &str, tg_user_id: i64, now: i64) -> AppResult<Option<MallCdKey>> {
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        let row = sqlx::query(
            "SELECT * FROM mall_cdkeys WHERE item_id = ? AND status = 'available' ORDER BY created_at ASC LIMIT 1",
        )
        .bind(item_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_err)?;

        let Some(r) = row else {
            tx.rollback().await.ok();
            return Ok(None);
        };
        let key_id: String = r.get("id");
        let upd = sqlx::query(
            "UPDATE mall_cdkeys SET status = 'claimed', claimed_by_tg_id = ?, claimed_at = ? WHERE id = ? AND status = 'available'",
        )
        .bind(tg_user_id)
        .bind(now)
        .bind(&key_id)
        .execute(&mut *tx)
        .await
        .map_err(map_err)?;

        if upd.rows_affected() == 0 {
            tx.rollback().await.ok();
            return Ok(None);
        }
        tx.commit().await.map_err(map_err)?;

        Ok(Some(MallCdKey {
            id: key_id,
            item_id: r.get("item_id"),
            group_id: r.get("group_id"),
            code: r.get("code"),
            status: "claimed".into(),
            claimed_by_tg_id: Some(tg_user_id),
            claimed_at: Some(now),
            created_at: r.get("created_at"),
        }))
    }

    async fn count_available_cdkeys(&self, item_id: &str) -> AppResult<i64> {
        let cnt: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM mall_cdkeys WHERE item_id = ? AND status = 'available'",
        )
        .bind(item_id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(cnt)
    }

    async fn create_packet_accounted(&self, packet: &RedPacket) -> AppResult<bool> {
        crate::redpacket_accounting::create_packet(&self.pool, packet).await
    }

    async fn claim_packet_accounted(&self, packet_id: &str, claim: &RedPacketClaim) -> AppResult<Option<(RedPacket, i64, i64)>> {
        crate::redpacket_accounting::claim_packet(&self.pool, packet_id, claim).await
    }

    async fn expire_packet_accounted(&self, packet_id: &str, now: i64) -> AppResult<Option<(RedPacket, i64)>> {
        crate::redpacket_accounting::expire_packet(&self.pool, packet_id, now).await
    }

    async fn cancel_unpublished_packet(&self, packet_id: &str, now: i64) -> AppResult<Option<(RedPacket, i64)>> {
        crate::redpacket_accounting::cancel_unpublished_packet(&self.pool, packet_id, now).await
    }

    async fn set_packet_message_id(&self, packet_id: &str, message_id: i64) -> AppResult<()> {
        let result = sqlx::query("UPDATE red_packets SET tg_message_id=? WHERE id=? AND tg_message_id=0")
            .bind(message_id).bind(packet_id).execute(&self.pool).await.map_err(map_err)?;
        if result.rows_affected() != 1 {
            return Err(AppError::Conflict("红包消息已设置或红包不存在".into()));
        }
        Ok(())
    }

    async fn create_red_packet(&self, p: &RedPacket) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO red_packets (id, bot_id, group_id, tg_chat_id, tg_message_id, creator_tg_id, creator_name, packet_type, password, total_points, remaining_points, total_count, remaining_count, expires_at, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&p.id)
        .bind(&p.bot_id)
        .bind(&p.group_id)
        .bind(p.tg_chat_id)
        .bind(p.tg_message_id)
        .bind(p.creator_tg_id)
        .bind(&p.creator_name)
        .bind(&p.packet_type)
        .bind(&p.password)
        .bind(p.total_points)
        .bind(p.remaining_points)
        .bind(p.total_count)
        .bind(p.remaining_count)
        .bind(p.expires_at)
        .bind(&p.status)
        .bind(p.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_red_packet(&self, id: &str) -> AppResult<Option<RedPacket>> {
        let row = sqlx::query("SELECT * FROM red_packets WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.map(|r| RedPacket {
            id: r.get("id"),
            bot_id: r.get("bot_id"),
            group_id: r.get("group_id"),
            tg_chat_id: r.get("tg_chat_id"),
            tg_message_id: r.get("tg_message_id"),
            creator_tg_id: r.get("creator_tg_id"),
            creator_name: r.get("creator_name"),
            packet_type: r.get("packet_type"),
            password: r.get("password"),
            total_points: r.get("total_points"),
            remaining_points: r.get("remaining_points"),
            total_count: r.get("total_count"),
            remaining_count: r.get("remaining_count"),
            expires_at: r.get("expires_at"),
            status: r.get("status"),
            created_at: r.get("created_at"),
        }))
    }

    async fn list_red_packets(&self, group_id: &str, limit: i64) -> AppResult<Vec<RedPacket>> {
        let rows = sqlx::query("SELECT * FROM red_packets WHERE group_id = ? ORDER BY created_at DESC LIMIT ?")
            .bind(group_id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| RedPacket {
                id: r.get("id"),
                bot_id: r.get("bot_id"),
                group_id: r.get("group_id"),
                tg_chat_id: r.get("tg_chat_id"),
                tg_message_id: r.get("tg_message_id"),
                creator_tg_id: r.get("creator_tg_id"),
                creator_name: r.get("creator_name"),
                packet_type: r.get("packet_type"),
                password: r.get("password"),
                total_points: r.get("total_points"),
                remaining_points: r.get("remaining_points"),
                total_count: r.get("total_count"),
                remaining_count: r.get("remaining_count"),
                expires_at: r.get("expires_at"),
                status: r.get("status"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn update_red_packet(&self, p: &RedPacket) -> AppResult<()> {
        sqlx::query("UPDATE red_packets SET tg_message_id=?, remaining_points=?, remaining_count=?, status=? WHERE id=?")
            .bind(p.tg_message_id)
            .bind(p.remaining_points)
            .bind(p.remaining_count)
            .bind(&p.status)
            .bind(&p.id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn claim_red_packet_atomic(&self, packet_id: &str, claim: &RedPacketClaim) -> AppResult<Option<RedPacket>> {
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        let ins = sqlx::query(
            "INSERT OR IGNORE INTO red_packet_claims (id, packet_id, tg_user_id, display_name, amount, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&claim.id)
        .bind(packet_id)
        .bind(claim.tg_user_id)
        .bind(&claim.display_name)
        .bind(claim.amount)
        .bind(claim.created_at)
        .execute(&mut *tx)
        .await
        .map_err(map_err)?;

        if ins.rows_affected() == 0 {
            tx.rollback().await.ok();
            return Ok(None);
        }

        let upd = sqlx::query(
            "UPDATE red_packets SET remaining_points = remaining_points - ?, remaining_count = remaining_count - 1, status = CASE WHEN remaining_count - 1 <= 0 THEN 'finished' ELSE 'active' END WHERE id = ? AND status = 'active' AND remaining_count > 0 AND remaining_points >= ?",
        )
        .bind(claim.amount)
        .bind(packet_id)
        .bind(claim.amount)
        .execute(&mut *tx)
        .await
        .map_err(map_err)?;

        if upd.rows_affected() == 0 {
            tx.rollback().await.ok();
            return Ok(None);
        }
        tx.commit().await.map_err(map_err)?;
        self.get_red_packet(packet_id).await
    }

    async fn list_red_packet_claims(&self, packet_id: &str) -> AppResult<Vec<RedPacketClaim>> {
        let rows = sqlx::query("SELECT * FROM red_packet_claims WHERE packet_id = ? ORDER BY created_at ASC")
            .bind(packet_id)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| RedPacketClaim {
                id: r.get("id"),
                packet_id: r.get("packet_id"),
                tg_user_id: r.get("tg_user_id"),
                display_name: r.get("display_name"),
                amount: r.get("amount"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn get_user_streak(&self, group_id: &str, tg_user_id: i64) -> AppResult<Option<UserStreak>> {
        let row = sqlx::query("SELECT * FROM user_streaks WHERE group_id = ? AND tg_user_id = ?")
            .bind(group_id)
            .bind(tg_user_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.map(|r| UserStreak {
            group_id: r.get("group_id"),
            tg_user_id: r.get("tg_user_id"),
            current_streak: r.get("current_streak"),
            max_streak: r.get("max_streak"),
            last_active_date: r.get("last_active_date"),
            updated_at: r.get("updated_at"),
        }))
    }

    async fn upsert_user_streak(&self, s: &UserStreak) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO user_streaks (group_id, tg_user_id, current_streak, max_streak, last_active_date, updated_at) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(group_id, tg_user_id) DO UPDATE SET current_streak=excluded.current_streak, max_streak=excluded.max_streak, last_active_date=excluded.last_active_date, updated_at=excluded.updated_at",
        )
        .bind(&s.group_id)
        .bind(s.tg_user_id)
        .bind(s.current_streak)
        .bind(s.max_streak)
        .bind(&s.last_active_date)
        .bind(s.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn create_invite_link(&self, rec: &InviteLinkRecord) -> AppResult<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO invite_links (id, group_id, creator_tg_id, creator_name, invite_url, name, creates_join_request, uses_count, is_revoked, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&rec.id)
        .bind(&rec.group_id)
        .bind(rec.creator_tg_id)
        .bind(&rec.creator_name)
        .bind(&rec.invite_url)
        .bind(&rec.name)
        .bind(if rec.creates_join_request { 1 } else { 0 })
        .bind(rec.uses_count)
        .bind(if rec.is_revoked { 1 } else { 0 })
        .bind(rec.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn get_user_invite_link(&self, group_id: &str, creator_tg_id: i64) -> AppResult<Option<InviteLinkRecord>> {
        let row = sqlx::query(
            "SELECT * FROM invite_links WHERE group_id = ? AND creator_tg_id = ? AND is_revoked = 0 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(group_id)
        .bind(creator_tg_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(row.map(|r| InviteLinkRecord {
            id: r.get("id"),
            group_id: r.get("group_id"),
            creator_tg_id: r.get("creator_tg_id"),
            creator_name: r.get("creator_name"),
            invite_url: r.get("invite_url"),
            name: r.get("name"),
            creates_join_request: r.get::<i64, _>("creates_join_request") != 0,
            uses_count: r.get("uses_count"),
            is_revoked: r.get::<i64, _>("is_revoked") != 0,
            created_at: r.get("created_at"),
        }))
    }

    async fn get_invite_link_by_url(&self, group_id: &str, invite_url: &str) -> AppResult<Option<InviteLinkRecord>> {
        let row = sqlx::query("SELECT * FROM invite_links WHERE group_id = ? AND invite_url = ? LIMIT 1")
            .bind(group_id)
            .bind(invite_url)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(row.map(|r| InviteLinkRecord {
            id: r.get("id"),
            group_id: r.get("group_id"),
            creator_tg_id: r.get("creator_tg_id"),
            creator_name: r.get("creator_name"),
            invite_url: r.get("invite_url"),
            name: r.get("name"),
            creates_join_request: r.get::<i64, _>("creates_join_request") != 0,
            uses_count: r.get("uses_count"),
            is_revoked: r.get::<i64, _>("is_revoked") != 0,
            created_at: r.get("created_at"),
        }))
    }

    async fn increment_invite_link_uses(&self, id: &str) -> AppResult<()> {
        sqlx::query("UPDATE invite_links SET uses_count = uses_count + 1 WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn list_invite_links(&self, group_id: &str, limit: i64) -> AppResult<Vec<InviteLinkRecord>> {
        let rows = sqlx::query("SELECT * FROM invite_links WHERE group_id = ? ORDER BY uses_count DESC, created_at DESC LIMIT ?")
            .bind(group_id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| InviteLinkRecord {
                id: r.get("id"),
                group_id: r.get("group_id"),
                creator_tg_id: r.get("creator_tg_id"),
                creator_name: r.get("creator_name"),
                invite_url: r.get("invite_url"),
                name: r.get("name"),
                creates_join_request: r.get::<i64, _>("creates_join_request") != 0,
                uses_count: r.get("uses_count"),
                is_revoked: r.get::<i64, _>("is_revoked") != 0,
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn create_lottery(&self, l: &Lottery) -> AppResult<()> {
        let cond_json = serde_json::to_string(&l.conditions).unwrap_or_else(|_| "{}".into());
        let command = tagebot_core::engine::lottery::normalize_join_command(&l.conditions.join_command)?;
        let result = sqlx::query(
            "INSERT INTO lotteries (id, bot_id, group_id, tg_chat_id, tg_message_id, title, description, prize, winner_count, cost_points, min_points, draw_type, draw_at, max_participants, conditions_json, status, created_by, created_at, drawn_at)
             SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
             WHERE ? <> 'active' OR ? = '' OR NOT EXISTS (SELECT 1 FROM lotteries WHERE group_id=? AND status='active' AND CASE WHEN substr(trim(COALESCE(json_extract(conditions_json,'$.join_command'),'')),1,1)='/' THEN lower(trim(json_extract(conditions_json,'$.join_command'))) ELSE trim(COALESCE(json_extract(conditions_json,'$.join_command'),'')) END = ?)",
        )
        .bind(&l.id)
        .bind(&l.bot_id)
        .bind(&l.group_id)
        .bind(l.tg_chat_id)
        .bind(l.tg_message_id)
        .bind(&l.title)
        .bind(&l.description)
        .bind(&l.prize)
        .bind(l.winner_count)
        .bind(l.cost_points)
        .bind(l.min_points)
        .bind(&l.draw_type)
        .bind(l.draw_at)
        .bind(l.max_participants)
        .bind(cond_json)
        .bind(&l.status)
        .bind(&l.created_by)
        .bind(l.created_at)
        .bind(l.drawn_at)
        .bind(&l.status).bind(&command).bind(&l.group_id).bind(&command)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        if result.rows_affected() == 0 { return Err(AppError::Conflict("本群已有进行中的抽奖使用该口令".into())); }
        Ok(())
    }

    async fn get_lottery(&self, id: &str) -> AppResult<Option<Lottery>> {
        let row = sqlx::query(
            "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l WHERE l.id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_err)?;
        if let Some(r) = row {
            let mut l = row_to_lottery(&r);
            l.prizes = self.list_lottery_prizes(&l.id).await?;
            Ok(Some(l))
        } else {
            Ok(None)
        }
    }

    async fn list_lotteries(&self, group_id: Option<&str>, owner_user_id: Option<&str>) -> AppResult<Vec<Lottery>> {
        let rows = match (group_id, owner_user_id) {
            (Some(gid), Some(owner)) => sqlx::query(
                "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l INNER JOIN groups g ON l.group_id = g.id AND l.bot_id = g.bot_id INNER JOIN bots b ON g.bot_id = b.id WHERE l.group_id = ? AND EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=l.group_id AND ga.user_id = ?) ORDER BY l.created_at DESC",
            )
            .bind(gid)
            .bind(owner)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?,
            (Some(gid), None) => sqlx::query(
                "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l WHERE l.group_id = ? ORDER BY l.created_at DESC",
            )
            .bind(gid)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?,
            (None, Some(owner)) => sqlx::query(
                "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l INNER JOIN bots b ON l.bot_id = b.id WHERE EXISTS (SELECT 1 FROM group_access_grants ga WHERE ga.group_id=l.group_id AND ga.user_id = ?) ORDER BY l.created_at DESC",
            )
            .bind(owner)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?,
            (None, None) => sqlx::query(
                "SELECT l.*, (SELECT COUNT(*) FROM lottery_entries e WHERE e.lottery_id = l.id) as participant_count FROM lotteries l ORDER BY l.created_at DESC",
            )
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?,
        };
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            let mut l = row_to_lottery(r);
            l.prizes = self.list_lottery_prizes(&l.id).await?;
            out.push(l);
        }
        Ok(out)
    }

    async fn update_lottery(&self, l: &Lottery) -> AppResult<()> {
        sqlx::query("UPDATE lotteries SET tg_message_id=?, winner_count=?, status=?, drawn_at=? WHERE id=?")
            .bind(l.tg_message_id)
            .bind(l.winner_count)
            .bind(&l.status)
            .bind(l.drawn_at)
            .bind(&l.id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn delete_lottery_if_inactive(&self, id: &str) -> AppResult<bool> {
        let mut tx = self.pool.begin().await.map_err(map_err)?;
        // Serialize against enrollment and draw operations before checking status.
        sqlx::query("UPDATE lotteries SET id=id WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_err)?;
        let status: Option<String> = sqlx::query_scalar("SELECT status FROM lotteries WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_err)?;
        if status.as_deref() == Some("active") || status.is_none() {
            tx.commit().await.map_err(map_err)?;
            return Ok(false);
        }

        sqlx::query("DELETE FROM scheduled_jobs WHERE job_type='lottery_draw' AND json_extract(payload_json,'$.lottery_id')=?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_err)?;
        sqlx::query("DELETE FROM lottery_entries WHERE lottery_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_err)?;
        sqlx::query("DELETE FROM lottery_prizes WHERE lottery_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_err)?;
        let deleted = sqlx::query("DELETE FROM lotteries WHERE id=? AND status<>'active'")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_err)?
            .rows_affected() == 1;
        tx.commit().await.map_err(map_err)?;
        Ok(deleted)
    }

    async fn add_lottery_prize(&self, p: &LotteryPrize) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO lottery_prizes (id, lottery_id, name, quantity, sort_order, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&p.id)
        .bind(&p.lottery_id)
        .bind(&p.name)
        .bind(p.quantity)
        .bind(p.sort_order)
        .bind(p.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn list_lottery_prizes(&self, lottery_id: &str) -> AppResult<Vec<LotteryPrize>> {
        let rows = sqlx::query("SELECT * FROM lottery_prizes WHERE lottery_id = ? ORDER BY sort_order ASC, created_at ASC")
            .bind(lottery_id)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| LotteryPrize {
                id: r.get("id"),
                lottery_id: r.get("lottery_id"),
                name: r.get("name"),
                quantity: r.get("quantity"),
                sort_order: r.get("sort_order"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn delete_lottery_prize(&self, prize_id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM lottery_prizes WHERE id = ?")
            .bind(prize_id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }


    async fn atomic_join_lottery(&self, e: &LotteryEntry, min_points: i64) -> AppResult<bool> {
        let mut tx=self.pool.begin().await.map_err(map_err)?;
        sqlx::query("UPDATE lotteries SET id=id WHERE id=?").bind(&e.lottery_id).execute(&mut *tx).await.map_err(map_err)?;
        let lottery=sqlx::query("SELECT group_id,status,draw_at,max_participants,min_points,cost_points,title FROM lotteries WHERE id=?").bind(&e.lottery_id)
            .fetch_optional(&mut *tx).await.map_err(map_err)?.ok_or_else(||AppError::NotFound("抽奖不存在".into()))?;
        let exists: i64=sqlx::query_scalar("SELECT COUNT(*) FROM lottery_entries WHERE lottery_id=? AND tg_user_id=?").bind(&e.lottery_id).bind(e.tg_user_id).fetch_one(&mut *tx).await.map_err(map_err)?;
        if exists>0 { tx.commit().await.map_err(map_err)?; return Ok(false); }
        let now=chrono::Utc::now().timestamp();
        if lottery.get::<String,_>("status")!="active" || lottery.get::<Option<i64>,_>("draw_at").is_some_and(|at|at<=now) {
            return Err(AppError::BadRequest("该抽奖已结束或超过报名截止时间".into()));
        }
        let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM lottery_entries WHERE lottery_id=?").bind(&e.lottery_id).fetch_one(&mut *tx).await.map_err(map_err)?;
        if lottery.get::<Option<i64>,_>("max_participants").is_some_and(|limit|limit>0 && count>=limit) {
            return Err(AppError::BadRequest("该抽奖报名人数已满".into()));
        }
        let gid:String=lottery.get("group_id");
        let row=sqlx::query("SELECT points FROM group_members WHERE group_id=? AND tg_user_id=?").bind(&gid).bind(e.tg_user_id)
            .fetch_optional(&mut *tx).await.map_err(map_err)?.ok_or_else(||AppError::BadRequest("请先在群内发送消息建立成员档案".into()))?;
        let balance:i64=row.get("points");
        let cost:i64=lottery.get("cost_points");
        let required=lottery.get::<i64,_>("min_points").max(min_points).max(0);
        if cost<0 || balance<required || balance<cost { return Err(AppError::BadRequest("积分不足，无法报名".into())); }
        sqlx::query("INSERT INTO lottery_entries (id,lottery_id,tg_user_id,username,display_name,is_winner,prize_name,created_at) VALUES (?,?,?,?,?,0,'',?)").bind(&e.id).bind(&e.lottery_id).bind(e.tg_user_id).bind(&e.username).bind(&e.display_name).bind(e.created_at)
            .execute(&mut *tx).await.map_err(map_err)?;
        if cost>0 {
            let balance_after=balance.checked_sub(cost).ok_or_else(||AppError::BadRequest("积分超出范围".into()))?;
            sqlx::query("UPDATE group_members SET points=?,updated_at=? WHERE group_id=? AND tg_user_id=?").bind(balance_after).bind(now).bind(&gid).bind(e.tg_user_id).execute(&mut *tx).await.map_err(map_err)?;
            sqlx::query("INSERT INTO points_ledger (id,group_id,tg_user_id,delta,balance_after,source,remark,created_at) VALUES (?,?,?,?,?,'lottery_cost',?,?)")
                .bind(format!("lottery-join:{}:{}",e.lottery_id,e.tg_user_id)).bind(&gid).bind(e.tg_user_id).bind(-cost).bind(balance_after)
                .bind(format!("参与抽奖：{}",lottery.get::<String,_>("title"))).bind(now).execute(&mut *tx).await.map_err(map_err)?;
        }
        tx.commit().await.map_err(map_err)?;
        Ok(true)
    }

    async fn set_lottery_join_command(&self, id: &str, command: &str) -> AppResult<bool> {
        let command = tagebot_core::engine::lottery::normalize_join_command(command)?;
        Ok(sqlx::query("UPDATE lotteries SET conditions_json=json_set(conditions_json,'$.join_command',?) WHERE id=? AND status='active' AND (?='' OR NOT EXISTS (SELECT 1 FROM lotteries other WHERE other.group_id=lotteries.group_id AND other.id<>lotteries.id AND other.status='active' AND CASE WHEN substr(trim(COALESCE(json_extract(other.conditions_json,'$.join_command'),'')),1,1)='/' THEN lower(trim(json_extract(other.conditions_json,'$.join_command'))) ELSE trim(COALESCE(json_extract(other.conditions_json,'$.join_command'),'')) END=?))")
            .bind(&command).bind(id).bind(&command).bind(&command).execute(&self.pool).await.map_err(map_err)?.rows_affected()>0)
    }

    async fn add_lottery_entry(&self, e: &LotteryEntry) -> AppResult<bool> {
        let res = sqlx::query(
            "INSERT OR IGNORE INTO lottery_entries (id, lottery_id, tg_user_id, username, display_name, is_winner, prize_name, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&e.id)
        .bind(&e.lottery_id)
        .bind(e.tg_user_id)
        .bind(&e.username)
        .bind(&e.display_name)
        .bind(if e.is_winner { 1 } else { 0 })
        .bind(&e.prize_name)
        .bind(e.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(res.rows_affected() > 0)
    }

    async fn list_lottery_entries(&self, lottery_id: &str) -> AppResult<Vec<LotteryEntry>> {
        let rows = sqlx::query("SELECT * FROM lottery_entries WHERE lottery_id = ? ORDER BY created_at ASC")
            .bind(lottery_id)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(lottery_entry_from_row).collect())
    }

    async fn mark_lottery_winners(&self, lottery_id:&str, winners:&[(i64,String)]) -> AppResult<()> {
        for (uid,prize) in winners { sqlx::query("UPDATE lottery_entries SET is_winner=1,prize_name=?,redeem_code='',redeem_status='pending',redeemed_by='',redeemed_at=NULL WHERE lottery_id=? AND tg_user_id=?").bind(prize).bind(lottery_id).bind(uid).execute(&self.pool).await.map_err(map_err)?; } Ok(())
    }
    async fn list_user_winning_entries(&self, bot_id:&str, user_id:i64, limit:i64)->AppResult<Vec<LotteryEntry>> {
        let rows=sqlx::query("SELECT e.*,COALESCE(c.code,'') AS current_redeem_code,c.expires_at AS redeem_code_expires_at FROM lottery_entries e JOIN lotteries l ON l.id=e.lottery_id LEFT JOIN lottery_redeem_codes c ON c.entry_id=e.id AND c.bot_id=l.bot_id AND c.group_id=l.group_id WHERE l.bot_id=? AND e.tg_user_id=? AND e.is_winner=1 ORDER BY e.created_at DESC LIMIT ?").bind(bot_id).bind(user_id).bind(limit).fetch_all(&self.pool).await.map_err(map_err)?;
        Ok(rows.iter().map(lottery_entry_from_row).collect())
    }
    async fn get_current_lottery_redeem_code(&self,bot_id:&str,group_id:&str,entry_id:&str,now:i64)->AppResult<Option<(String,i64)>> {
        sqlx::query_as::<_,(String,i64)>("SELECT code,expires_at FROM lottery_redeem_codes WHERE bot_id=? AND group_id=? AND entry_id=? AND expires_at>? AND redeemed_at IS NULL").bind(bot_id).bind(group_id).bind(entry_id).bind(now).fetch_optional(&self.pool).await.map_err(map_err)
    }
    async fn issue_lottery_redeem_code(&self,bot_id:&str,group_id:&str,entry_id:&str,code:&str,now:i64,expires_at:i64)->AppResult<bool> {
        let mut tx=self.pool.begin().await.map_err(map_err)?;
        sqlx::query("DELETE FROM lottery_redeem_codes WHERE bot_id=? AND group_id=? AND entry_id=? AND redeemed_at IS NULL AND expires_at<=?").bind(bot_id).bind(group_id).bind(entry_id).bind(now).execute(&mut *tx).await.map_err(map_err)?;
        let res=sqlx::query("INSERT INTO lottery_redeem_codes(bot_id,group_id,code,entry_id,expires_at,created_at) SELECT l.bot_id,l.group_id,?,?,?,? FROM lottery_entries e JOIN lotteries l ON l.id=e.lottery_id WHERE e.id=? AND e.is_winner=1 AND e.redeem_status='pending' AND l.bot_id=? AND l.group_id=? ON CONFLICT DO NOTHING").bind(code).bind(entry_id).bind(expires_at).bind(now).bind(entry_id).bind(bot_id).bind(group_id).execute(&mut *tx).await.map_err(map_err)?;
        tx.commit().await.map_err(map_err)?; Ok(res.rows_affected()==1)
    }
    async fn get_lottery_entry_by_redeem_code(&self,bot_id:&str,group_id:&str,code:&str)->AppResult<Option<LotteryEntry>> {
        let row=sqlx::query("SELECT e.*,c.code AS current_redeem_code,c.expires_at AS redeem_code_expires_at FROM lottery_redeem_codes c JOIN lottery_entries e ON e.id=c.entry_id JOIN lotteries l ON l.id=e.lottery_id AND l.bot_id=c.bot_id AND l.group_id=c.group_id WHERE c.bot_id=? AND c.group_id=? AND c.code=? LIMIT 1").bind(bot_id).bind(group_id).bind(code).fetch_optional(&self.pool).await.map_err(map_err)?;
        Ok(row.as_ref().map(lottery_entry_from_row))
    }
    async fn mark_lottery_entry_redeemed(&self,bot_id:&str,group_id:&str,entry_id:&str,code:&str,operator:&str,now:i64)->AppResult<bool> {
        let mut tx=self.pool.begin().await.map_err(map_err)?;
        let res=sqlx::query("UPDATE lottery_entries SET redeem_status='used',redeemed_by=?,redeemed_at=? WHERE id=? AND is_winner=1 AND redeem_status='pending' AND EXISTS(SELECT 1 FROM lotteries l JOIN lottery_redeem_codes c ON c.bot_id=l.bot_id AND c.group_id=l.group_id WHERE l.id=lottery_entries.lottery_id AND l.bot_id=? AND l.group_id=? AND c.entry_id=lottery_entries.id AND c.code=? AND c.expires_at>? AND c.redeemed_at IS NULL)").bind(operator).bind(now).bind(entry_id).bind(bot_id).bind(group_id).bind(code).bind(now).execute(&mut *tx).await.map_err(map_err)?;
        if res.rows_affected()==1 { sqlx::query("UPDATE lottery_redeem_codes SET redeemed_at=? WHERE bot_id=? AND group_id=? AND entry_id=? AND code=? AND redeemed_at IS NULL").bind(now).bind(bot_id).bind(group_id).bind(entry_id).bind(code).execute(&mut *tx).await.map_err(map_err)?; }
        tx.commit().await.map_err(map_err)?; Ok(res.rows_affected()==1)
    }
    async fn create_service_feedback_case(&self,c:&ServiceFeedbackCase)->AppResult<()> {
        sqlx::query("INSERT INTO service_feedback_cases(id,group_id,bot_id,tg_chat_id,tg_user_id,display_name,source_type,source_id,service_name,service_provider,due_at,status,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,'pending',?) ON CONFLICT DO NOTHING").bind(&c.id).bind(&c.group_id).bind(&c.bot_id).bind(c.tg_chat_id).bind(c.tg_user_id).bind(&c.display_name).bind(&c.source_type).bind(&c.source_id).bind(&c.service_name).bind(&c.service_provider).bind(c.due_at).bind(c.created_at).execute(&self.pool).await.map_err(map_err)?; Ok(())
    }
    async fn get_service_feedback_case(&self,id:&str)->AppResult<Option<ServiceFeedbackCase>> {let r=sqlx::query("SELECT * FROM service_feedback_cases WHERE id=?").bind(id).fetch_optional(&self.pool).await.map_err(map_err)?;Ok(r.as_ref().map(feedback_case_from_row))}
    async fn list_service_feedback_cases(&self,bot_id:&str,group_id:&str,user_id:Option<i64>,limit:i64)->AppResult<Vec<ServiceFeedbackCase>> {
        let rows=if let Some(uid)=user_id {sqlx::query("SELECT * FROM service_feedback_cases WHERE bot_id=? AND group_id=? AND tg_user_id=? ORDER BY due_at ASC LIMIT ?").bind(bot_id).bind(group_id).bind(uid).bind(limit).fetch_all(&self.pool).await.map_err(map_err)?}else{sqlx::query("SELECT * FROM service_feedback_cases WHERE bot_id=? AND group_id=? ORDER BY created_at DESC LIMIT ?").bind(bot_id).bind(group_id).bind(limit).fetch_all(&self.pool).await.map_err(map_err)?};Ok(rows.iter().map(feedback_case_from_row).collect())
    }
    async fn list_due_service_feedback_cases(&self,now:i64,limit:i64)->AppResult<Vec<ServiceFeedbackCase>> {let rows=sqlx::query("SELECT * FROM service_feedback_cases WHERE status='pending' AND due_at<=? ORDER BY due_at ASC LIMIT ?").bind(now).bind(limit).fetch_all(&self.pool).await.map_err(map_err)?;Ok(rows.iter().map(feedback_case_from_row).collect())}
    async fn claim_service_feedback_case(&self,id:&str,bot_id:&str,group_id:&str,now:i64)->AppResult<bool> {let r=sqlx::query("UPDATE service_feedback_cases SET status='processing' WHERE id=? AND bot_id=? AND group_id=? AND status='pending' AND due_at<=?").bind(id).bind(bot_id).bind(group_id).bind(now).execute(&self.pool).await.map_err(map_err)?;Ok(r.rows_affected()==1)}
    async fn mark_service_feedback_penalty_applied(&self,id:&str,bot_id:&str,group_id:&str,at:i64)->AppResult<()> {sqlx::query("UPDATE service_feedback_cases SET penalty_applied_at=? WHERE id=? AND bot_id=? AND group_id=? AND status='processing' AND penalty_applied_at IS NULL").bind(at).bind(id).bind(bot_id).bind(group_id).execute(&self.pool).await.map_err(map_err)?;Ok(())}
    async fn release_service_feedback_case(&self,id:&str,bot_id:&str,group_id:&str)->AppResult<()> {sqlx::query("UPDATE service_feedback_cases SET status='pending' WHERE id=? AND bot_id=? AND group_id=? AND status='processing'").bind(id).bind(bot_id).bind(group_id).execute(&self.pool).await.map_err(map_err)?;Ok(())}
    async fn finish_service_feedback_overdue(&self,id:&str,bot_id:&str,group_id:&str,notice_at:i64,penalty_at:Option<i64>)->AppResult<()> {sqlx::query("UPDATE service_feedback_cases SET status='overdue',notice_sent_at=?,penalty_applied_at=COALESCE(?,penalty_applied_at) WHERE id=? AND bot_id=? AND group_id=? AND status='processing'").bind(notice_at).bind(penalty_at).bind(id).bind(bot_id).bind(group_id).execute(&self.pool).await.map_err(map_err)?;Ok(())}
    async fn get_service_feedback_session(&self,bot_id:&str,user_id:i64)->AppResult<Option<ServiceFeedbackSession>> {let r=sqlx::query("SELECT * FROM service_feedback_sessions WHERE bot_id=? AND tg_user_id=?").bind(bot_id).bind(user_id).fetch_optional(&self.pool).await.map_err(map_err)?;Ok(r.as_ref().map(feedback_session_from_row))}
    async fn save_service_feedback_session(&self,s:&ServiceFeedbackSession)->AppResult<()> {sqlx::query("INSERT INTO service_feedback_sessions(bot_id,group_id,tg_user_id,case_id,satisfaction_rating,service_quality_rating,staff_quality_rating,updated_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(bot_id,tg_user_id) DO UPDATE SET group_id=excluded.group_id,case_id=excluded.case_id,satisfaction_rating=excluded.satisfaction_rating,service_quality_rating=excluded.service_quality_rating,staff_quality_rating=excluded.staff_quality_rating,updated_at=excluded.updated_at").bind(&s.bot_id).bind(&s.group_id).bind(s.tg_user_id).bind(&s.case_id).bind(s.satisfaction_rating).bind(s.service_quality_rating).bind(s.staff_quality_rating).bind(s.updated_at).execute(&self.pool).await.map_err(map_err)?;Ok(())}
    async fn submit_service_feedback_report(&self,r:&ServiceFeedbackReport)->AppResult<bool> {
        let mut tx=self.pool.begin().await.map_err(map_err)?;
        let inserted=sqlx::query("INSERT INTO service_feedback_reports(id,case_id,group_id,bot_id,tg_user_id,satisfaction_rating,service_quality_rating,staff_quality_rating,report_text,created_at) SELECT ?,c.id,c.group_id,c.bot_id,c.tg_user_id,?,?,?,?,? FROM service_feedback_cases c JOIN service_feedback_sessions s ON s.case_id=c.id AND s.bot_id=c.bot_id AND s.group_id=c.group_id AND s.tg_user_id=c.tg_user_id WHERE c.id=? AND c.tg_user_id=? AND c.bot_id=? AND c.group_id=? ON CONFLICT(case_id) DO NOTHING").bind(&r.id).bind(r.satisfaction_rating).bind(r.service_quality_rating).bind(r.staff_quality_rating).bind(&r.report_text).bind(r.created_at).bind(&r.case_id).bind(r.tg_user_id).bind(&r.bot_id).bind(&r.group_id).execute(&mut *tx).await.map_err(map_err)?;
        if inserted.rows_affected()==1 {sqlx::query("UPDATE service_feedback_cases SET status=CASE WHEN due_at<? THEN 'submitted_late' ELSE 'submitted' END WHERE id=? AND tg_user_id=? AND status IN ('pending','processing','overdue')").bind(r.created_at).bind(&r.case_id).bind(r.tg_user_id).execute(&mut *tx).await.map_err(map_err)?;sqlx::query("DELETE FROM service_feedback_sessions WHERE bot_id=? AND tg_user_id=?").bind(&r.bot_id).bind(r.tg_user_id).execute(&mut *tx).await.map_err(map_err)?;}
        tx.commit().await.map_err(map_err)?;Ok(inserted.rows_affected()==1)
    }
    async fn list_service_feedback_reports(&self,bot_id:&str,group_id:&str,limit:i64)->AppResult<Vec<ServiceFeedbackReport>> {let rows=sqlx::query("SELECT * FROM service_feedback_reports WHERE bot_id=? AND group_id=? ORDER BY created_at DESC LIMIT ?").bind(bot_id).bind(group_id).bind(limit).fetch_all(&self.pool).await.map_err(map_err)?;Ok(rows.iter().map(feedback_report_from_row).collect())}

    async fn save_level_sync_job(&self, group_id: &str, after_user_id: i64, run_at: i64, error: Option<&str>) -> AppResult<()> {
        let payload = serde_json::json!({"group_id":group_id,"after_user_id":after_user_id}).to_string();
        sqlx::query("INSERT INTO scheduled_jobs (id,job_type,payload_json,run_at,status,last_error,created_at) VALUES (?, 'level_tag_sync', ?, ?, 'pending', ?, ?) ON CONFLICT(id) DO UPDATE SET payload_json=excluded.payload_json,run_at=excluded.run_at,status='pending',last_error=excluded.last_error")
            .bind(format!("level-tags:{group_id}")).bind(payload).bind(run_at).bind(error).bind(chrono::Utc::now().timestamp())
            .execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }
    async fn level_sync_member_ids(&self, group_id: &str, after_user_id: i64, limit: i64) -> AppResult<Vec<i64>> {
        sqlx::query_scalar("SELECT tg_user_id FROM group_members WHERE group_id=? AND tg_user_id>? ORDER BY tg_user_id LIMIT ?").bind(group_id).bind(after_user_id).bind(limit)
            .fetch_all(&self.pool).await.map_err(map_err)
    }

    async fn enqueue_job(&self, j: &ScheduledJob) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO scheduled_jobs (id, job_type, payload_json, run_at, status, last_error, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&j.id)
        .bind(&j.job_type)
        .bind(&j.payload_json)
        .bind(j.run_at)
        .bind(&j.status)
        .bind(&j.last_error)
        .bind(j.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn claim_anonymous_admin_command(&self,id:&str,now:i64)->AppResult<bool> {
        let result=sqlx::query("INSERT INTO scheduled_jobs (id,job_type,payload_json,run_at,status,created_at) VALUES (?, 'anonymous_admin_claim', '{}', ?, 'done', ?) ON CONFLICT(id) DO NOTHING")
            .bind(id).bind(now).bind(now).execute(&self.pool).await.map_err(map_err)?;
        Ok(result.rows_affected()==1)
    }

    async fn due_level_sync_jobs(&self, now: i64) -> AppResult<Vec<ScheduledJob>> {
        let rows = sqlx::query(
            "SELECT * FROM scheduled_jobs WHERE status = 'pending' AND job_type = 'level_tag_sync' AND run_at <= ? ORDER BY run_at ASC LIMIT ?",
        )
        .bind(now)
        .bind(1i64)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| ScheduledJob {
                id: r.get("id"),
                job_type: r.get("job_type"),
                payload_json: r.get("payload_json"),
                run_at: r.get("run_at"),
                status: r.get("status"),
                last_error: r.get("last_error"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn list_due_jobs(&self, now: i64, limit: i64) -> AppResult<Vec<ScheduledJob>> {
        let rows = sqlx::query(
            "SELECT * FROM scheduled_jobs WHERE status = 'pending' AND job_type <> 'level_tag_sync' AND run_at <= ? ORDER BY run_at ASC LIMIT ?",
        )
        .bind(now)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| ScheduledJob {
                id: r.get("id"),
                job_type: r.get("job_type"),
                payload_json: r.get("payload_json"),
                run_at: r.get("run_at"),
                status: r.get("status"),
                last_error: r.get("last_error"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn mark_job_done(&self, id: &str) -> AppResult<()> {
        sqlx::query("UPDATE scheduled_jobs SET status = 'done' WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn retry_job(&self, id: &str, run_at: i64, err: &str) -> AppResult<()> {
        sqlx::query("UPDATE scheduled_jobs SET run_at=?, last_error=? WHERE id=? AND status='pending'")
            .bind(run_at).bind(err).bind(id).execute(&self.pool).await.map_err(map_err)?;
        Ok(())
    }

    async fn mark_job_failed(&self, id: &str, err: &str) -> AppResult<()> {
        sqlx::query("UPDATE scheduled_jobs SET status = 'failed', last_error = ? WHERE id = ?")
            .bind(err)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn create_broadcast(&self, b: &BroadcastTask) -> AppResult<()> {
        let gids = serde_json::to_string(&b.target_group_ids).unwrap_or_else(|_| "[]".into());
        sqlx::query(
            "INSERT INTO broadcast_tasks (id, bot_id, created_by, content, parse_mode, target_group_ids_json, topic_id, status, sent_count, failed_count, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&b.id)
        .bind(&b.bot_id)
        .bind(&b.created_by)
        .bind(&b.content)
        .bind(&b.parse_mode)
        .bind(gids)
        .bind(b.topic_id)
        .bind(&b.status)
        .bind(b.sent_count)
        .bind(b.failed_count)
        .bind(b.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn list_broadcasts(&self, owner_user_id: Option<&str>, limit: i64) -> AppResult<Vec<BroadcastTask>> {
        let rows = if let Some(owner) = owner_user_id {
            sqlx::query(
                "SELECT t.* FROM broadcast_tasks t JOIN bots b ON t.bot_id=b.id WHERE CASE WHEN json_valid(t.target_group_ids_json) THEN CASE WHEN json_type(t.target_group_ids_json)='array' THEN json_array_length(t.target_group_ids_json)>0 AND NOT EXISTS (SELECT 1 FROM json_each(t.target_group_ids_json) j WHERE NOT EXISTS (SELECT 1 FROM group_access_grants ga JOIN groups g ON g.id=ga.group_id WHERE ga.user_id=? AND ga.group_id=j.value AND g.bot_id=t.bot_id AND COALESCE(json_extract(g.settings_json,'$.removed_from_management'),0)=0)) ELSE 0 END ELSE 0 END ORDER BY t.created_at DESC LIMIT ?",
            )
            .bind(owner)
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?
        } else {
            sqlx::query("SELECT * FROM broadcast_tasks ORDER BY created_at DESC LIMIT ?")
                .bind(limit)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        };
        Ok(rows
            .iter()
            .map(|r| {
                let gids_str: String = r.get("target_group_ids_json");
                BroadcastTask {
                    id: r.get("id"),
                    bot_id: r.get("bot_id"),
                    created_by: r.get("created_by"),
                    content: r.get("content"),
                    parse_mode: r.get("parse_mode"),
                    target_group_ids: serde_json::from_str(&gids_str).unwrap_or_default(),
                    topic_id: r.get("topic_id"),
                    status: r.get("status"),
                    sent_count: r.get("sent_count"),
                    failed_count: r.get("failed_count"),
                    created_at: r.get("created_at"),
                }
            })
            .collect())
    }

    async fn update_broadcast(&self, b: &BroadcastTask) -> AppResult<()> {
        sqlx::query("UPDATE broadcast_tasks SET status=?, sent_count=?, failed_count=? WHERE id=?")
            .bind(&b.status)
            .bind(b.sent_count)
            .bind(b.failed_count)
            .bind(&b.id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    async fn add_audit_log(&self, l: &AuditLog) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO audit_logs (id, user_id, username, action, target_type, target_id, detail, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&l.id)
        .bind(&l.user_id)
        .bind(&l.username)
        .bind(&l.action)
        .bind(&l.target_type)
        .bind(&l.target_id)
        .bind(&l.detail)
        .bind(l.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    async fn list_audit_logs(&self, limit: i64) -> AppResult<Vec<AuditLog>> {
        let rows = sqlx::query("SELECT * FROM audit_logs ORDER BY created_at DESC LIMIT ?")
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(rows
            .iter()
            .map(|r| AuditLog {
                id: r.get("id"),
                user_id: r.get("user_id"),
                username: r.get("username"),
                action: r.get("action"),
                target_type: r.get("target_type"),
                target_id: r.get("target_id"),
                detail: r.get("detail"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    async fn get_dashboard_stats(&self, owner_user_id: Option<&str>) -> AppResult<DashboardStats> {
        if let Some(owner) = owner_user_id {
            let row = sqlx::query(r#"WITH accessible_groups AS (SELECT g.id,g.bot_id FROM groups g JOIN bots b ON b.id=g.bot_id JOIN group_access_grants ga ON ga.group_id=g.id WHERE ga.user_id=?1 AND COALESCE(json_extract(g.settings_json,'$.removed_from_management'),0)=0) SELECT (SELECT COUNT(DISTINCT bot_id) FROM accessible_groups) AS total_bots,(SELECT COUNT(DISTINCT a.bot_id) FROM accessible_groups a JOIN bots b ON b.id=a.bot_id WHERE b.is_active=1) AS active_bots,(SELECT COUNT(*) FROM accessible_groups) AS total_groups,(SELECT COUNT(*) FROM group_members m JOIN accessible_groups a ON a.id=m.group_id) AS total_members,(SELECT COALESCE(SUM(m.points),0) FROM group_members m JOIN accessible_groups a ON a.id=m.group_id) AS total_points_issued,(SELECT COUNT(*) FROM lotteries l JOIN accessible_groups a ON a.id=l.group_id AND a.bot_id=l.bot_id WHERE l.status='active') AS active_lotteries,(SELECT COUNT(*) FROM pending_verifications v JOIN accessible_groups a ON a.id=v.group_id AND a.bot_id=v.bot_id WHERE v.status='pending') AS pending_verifications"#).bind(owner).fetch_one(&self.pool).await.map_err(map_err)?;
            return Ok(DashboardStats {
                total_bots: row.get("total_bots"), active_bots: row.get("active_bots"), total_groups: row.get("total_groups"),
                total_members: row.get("total_members"), total_points_issued: row.get("total_points_issued"),
                active_lotteries: row.get("active_lotteries"), pending_verifications: row.get("pending_verifications"), total_users: 0,
            });
        }

        let total_bots: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bots")
            .fetch_one(&self.pool)
            .await
            .map_err(map_err)?;
        let active_bots: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bots WHERE is_active = 1")
            .fetch_one(&self.pool)
            .await
            .map_err(map_err)?;
        let total_groups: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM groups g JOIN bots b ON g.bot_id = b.id")
            .fetch_one(&self.pool)
            .await
            .map_err(map_err)?;
        let total_members: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM group_members m JOIN groups g ON m.group_id = g.id JOIN bots b ON g.bot_id = b.id")
            .fetch_one(&self.pool)
            .await
            .map_err(map_err)?;
        let total_points_issued: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(m.points), 0) FROM group_members m JOIN groups g ON m.group_id = g.id JOIN bots b ON g.bot_id = b.id")
                .fetch_one(&self.pool)
                .await
                .map_err(map_err)?;
        let active_lotteries: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM lotteries l JOIN bots b ON l.bot_id = b.id WHERE l.status = 'active'")
                .fetch_one(&self.pool)
                .await
                .map_err(map_err)?;
        let pending_verifications: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pending_verifications v JOIN bots b ON v.bot_id = b.id WHERE v.status = 'pending'",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(map_err)?;
        let total_users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&self.pool)
            .await
            .map_err(map_err)?;

        Ok(DashboardStats {
            total_bots,
            active_bots,
            total_groups,
            total_members,
            total_points_issued,
            active_lotteries,
            pending_verifications,
            total_users,
        })
    }
}
