//! Multi-group lottery redemptions and feedback must stay in their source group.
use crate::{storage_postgres::PostgresStorage, storage_sqlite::SqliteStorage};
use tagebot_core::{models::*, traits::StorageRepo};
use uuid::Uuid;

fn bot(id: &str, owner_id: &str, tg_bot_id: i64) -> BotRecord {
    BotRecord {
        id: id.into(), owner_user_id: owner_id.into(), name: "Bot".into(),
        username: "TestBot".into(), tg_bot_id, token_encrypted: "encrypted".into(),
        webhook_secret: "secret".into(), webhook_url: String::new(), mode: "webhook".into(),
        is_active: true, last_error: None, created_at: 1, updated_at: 1,
    }
}

fn group(id: &str, bot_id: &str, chat_id: i64) -> GroupRecord {
    GroupRecord {
        id: id.into(), bot_id: bot_id.into(), tg_chat_id: chat_id,
        title: format!("Group {id}"), chat_type: "supergroup".into(), is_forum: false,
        is_active: true, settings: GroupSettings::default(), created_at: 1, updated_at: 1,
    }
}

fn lottery(id: &str, group: &GroupRecord) -> Lottery {
    Lottery {
        id: id.into(), bot_id: group.bot_id.clone(), group_id: group.id.clone(), tg_chat_id: group.tg_chat_id,
        tg_message_id: 0, title: format!("Lottery {id}"), description: String::new(), prize: "Prize".into(),
        winner_count: 1, cost_points: 0, min_points: 0, draw_type: "manual".into(), draw_at: None,
        max_participants: None, conditions: LotteryConditions::default(), prizes: Vec::new(), status: "active".into(),
        created_by: "owner".into(), created_at: 1, drawn_at: None, participant_count: 0,
    }
}

fn entry(lottery_id: &str, id: &str, user_id: i64) -> LotteryEntry {
    LotteryEntry {
        id: id.into(), lottery_id: lottery_id.into(), tg_user_id: user_id, username: format!("user{user_id}"),
        display_name: format!("Member {user_id}"), is_winner: false, prize_name: String::new(),
        redeem_code: String::new(), redeem_status: String::new(), redeemed_by: String::new(), redeemed_at: None,
        redeem_code_expires_at: None, created_at: 1,
    }
}

async fn assert_redemption_and_feedback_scope(repo: &dyn StorageRepo, prefix: &str) {
    let bot_id=format!("bot-{prefix}");
    let owner_id=format!("owner-{prefix}");
    let user = User {id:owner_id.clone(),username:format!("user-{prefix}"),password_hash:"test".into(),role:"tenant_admin".into(),
        totp_secret:None,totp_enabled:false,telegram_id:None,is_active:true,created_at:1,updated_at:1};
    repo.create_user(&user).await.unwrap();
    let raw=Uuid::new_v4();
    let tg_bot_id=i64::from_be_bytes(raw.as_bytes()[..8].try_into().unwrap()) & i64::MAX;
    let bot = bot(&bot_id,&owner_id,tg_bot_id);
    repo.create_bot(&bot).await.unwrap();
    let a = group(&format!("group-a-{prefix}"),&bot_id,-1001);
    let b = group(&format!("group-b-{prefix}"),&bot_id,-1002);
    repo.upsert_group(&a).await.unwrap();
    repo.upsert_group(&b).await.unwrap();
    let la = lottery(&format!("lottery-a-{prefix}"), &a);
    let lb = lottery(&format!("lottery-b-{prefix}"), &b);
    repo.create_lottery(&la).await.unwrap();
    repo.create_lottery(&lb).await.unwrap();
    let ea = entry(&la.id, &format!("entry-a-{prefix}"), 41);
    let eb = entry(&lb.id, &format!("entry-b-{prefix}"), 41);
    assert!(repo.add_lottery_entry(&ea).await.unwrap());
    assert!(repo.add_lottery_entry(&eb).await.unwrap());
    repo.mark_lottery_winners(&la.id, &[(41, "Prize A".into())]).await.unwrap();
    repo.mark_lottery_winners(&lb.id, &[(41, "Prize B".into())]).await.unwrap();

    assert!(repo.issue_lottery_redeem_code(&bot.id, &a.id, &ea.id, "1234", 100, 1000).await.unwrap());
    assert!(repo.issue_lottery_redeem_code(&bot.id, &b.id, &eb.id, "5678", 100, 1000).await.unwrap());
    assert_eq!(repo.get_lottery_entry_by_redeem_code(&bot.id, &a.id, "1234").await.unwrap().unwrap().id, ea.id);
    assert_eq!(repo.get_lottery_entry_by_redeem_code(&bot.id, &b.id, "5678").await.unwrap().unwrap().id, eb.id);
    assert!(repo.get_lottery_entry_by_redeem_code(&bot.id, &a.id, "5678").await.unwrap().is_none());
    assert!(repo.get_lottery_entry_by_redeem_code("other-bot", &a.id, "1234").await.unwrap().is_none());
    assert!(!repo.issue_lottery_redeem_code(&bot.id, &b.id, &ea.id, "9876", 100, 1000).await.unwrap());
    assert!(!repo.mark_lottery_entry_redeemed(&bot.id, &b.id, &ea.id, "1234", "admin", 200).await.unwrap());
    assert!(repo.mark_lottery_entry_redeemed(&bot.id, &a.id, &ea.id, "1234", "admin", 200).await.unwrap());
    assert!(!repo.mark_lottery_entry_redeemed(&bot.id, &a.id, &ea.id, "1234", "admin", 201).await.unwrap());

    let case_a = ServiceFeedbackCase {
        id: format!("case-a-{prefix}"), group_id: a.id.clone(), bot_id: bot.id.clone(), tg_chat_id: a.tg_chat_id,
        tg_user_id: 41, display_name: "Member 41".into(), source_type: "test".into(), source_id: "shared-source".into(),
        service_name: "Service A".into(), service_provider: String::new(), due_at: 1000, status: "pending".into(),
        notice_sent_at: None, penalty_applied_at: None, created_at: 100,
    };
    let case_b = ServiceFeedbackCase { id: format!("case-b-{prefix}"), group_id: b.id.clone(), tg_chat_id: b.tg_chat_id,
        service_name: "Service B".into(), ..case_a.clone() };
    repo.create_service_feedback_case(&case_a).await.unwrap();
    repo.create_service_feedback_case(&case_b).await.unwrap();
    assert_eq!(repo.list_service_feedback_cases(&bot.id, &a.id, Some(41), 20).await.unwrap().len(), 1);
    assert_eq!(repo.list_service_feedback_cases(&bot.id, &b.id, Some(41), 20).await.unwrap().len(), 1);
    assert!(repo.list_service_feedback_cases("other-bot", &a.id, Some(41), 20).await.unwrap().is_empty());
    assert!(!repo.claim_service_feedback_case(&case_a.id,&bot.id,&b.id,1000).await.unwrap());
    assert!(repo.claim_service_feedback_case(&case_a.id,&bot.id,&a.id,1000).await.unwrap());
    repo.mark_service_feedback_penalty_applied(&case_a.id,&bot.id,&b.id,200).await.unwrap();
    assert_eq!(repo.get_service_feedback_case(&case_a.id).await.unwrap().unwrap().penalty_applied_at,None);
    repo.mark_service_feedback_penalty_applied(&case_a.id,&bot.id,&a.id,200).await.unwrap();
    assert_eq!(repo.get_service_feedback_case(&case_a.id).await.unwrap().unwrap().penalty_applied_at,Some(200));
    repo.release_service_feedback_case(&case_a.id,&bot.id,&b.id).await.unwrap();
    assert_eq!(repo.get_service_feedback_case(&case_a.id).await.unwrap().unwrap().status,"processing");
    repo.release_service_feedback_case(&case_a.id,&bot.id,&a.id).await.unwrap();

    let session = ServiceFeedbackSession {
        bot_id: bot.id.clone(), group_id: a.id.clone(), tg_user_id: 41, case_id: case_a.id.clone(),
        satisfaction_rating: Some(5), service_quality_rating: Some(4), staff_quality_rating: Some(5), updated_at: 100,
    };
    repo.save_service_feedback_session(&session).await.unwrap();
    let mismatched_report = ServiceFeedbackReport {
        id: format!("report-wrong-{prefix}"), case_id: case_a.id.clone(), group_id: b.id.clone(), bot_id: bot.id.clone(),
        tg_user_id: 41, satisfaction_rating: 5, service_quality_rating: 4, staff_quality_rating: 5,
        report_text: "must not be attached to group B".into(), created_at: 200,
    };
    assert!(!repo.submit_service_feedback_report(&mismatched_report).await.unwrap());
    let report = ServiceFeedbackReport { id: format!("report-a-{prefix}"), group_id: a.id.clone(), ..mismatched_report };
    assert!(repo.submit_service_feedback_report(&report).await.unwrap());
    assert_eq!(repo.list_service_feedback_reports(&bot.id, &a.id, 20).await.unwrap().len(), 1);
    assert!(repo.list_service_feedback_reports(&bot.id, &b.id, 20).await.unwrap().is_empty());

}

#[tokio::test]
async fn redeem_codes_and_feedback_are_scoped_to_bot_and_group() {
    let path = std::env::temp_dir().join(format!("tagebot-redeem-scope-{}.db", Uuid::new_v4()));
    let repo = SqliteStorage::connect(&format!("sqlite://{}", path.display())).await.unwrap();
    assert_redemption_and_feedback_scope(&repo,&Uuid::new_v4().simple().to_string()).await;
    drop(repo);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
#[ignore="requires TAGEBOT_TEST_POSTGRES_URL pointing to a disposable PostgreSQL database"]
async fn postgres_redeem_codes_and_feedback_are_scoped_to_bot_and_group() {
    let url=std::env::var("TAGEBOT_TEST_POSTGRES_URL").or_else(|_|std::env::var("TELEOPS_TEST_POSTGRES_URL"))
        .expect("TAGEBOT_TEST_POSTGRES_URL must point to a disposable test database");
    let repo=PostgresStorage::connect(&url).await.unwrap();
    assert_redemption_and_feedback_scope(&repo,&Uuid::new_v4().simple().to_string()).await;
}
