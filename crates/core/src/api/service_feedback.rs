use crate::api::middleware::{ensure_group_access, AuthUser};
use crate::error::{AppError, AppResult};
use crate::models::ServiceFeedbackConfig;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};

pub async fn get_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
) -> AppResult<Json<Value>> {
    let (group, _) = ensure_group_access(&state, &auth, &group_id).await?;
    Ok(Json(
        json!({"ok":true,"settings":group.settings.service_feedback}),
    ))
}

pub async fn put_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
    Json(mut config): Json<ServiceFeedbackConfig>,
) -> AppResult<Json<Value>> {
    ensure_group_access(&state, &auth, &group_id).await?;
    let _lock = crate::engine::lottery::acquire_command_config_lock(&group_id)?;
    let (mut group, _) = ensure_group_access(&state, &auth, &group_id).await?;
    config.service_label = config.service_label.trim().to_string();
    let valid_action = matches!(
        config.penalty_action.as_str(),
        "none" | "deduct_points" | "mute" | "ban"
    );
    if !(1..=365).contains(&config.due_days)
        || !valid_action
        || !(1..=1_000_000).contains(&config.penalty_points)
        || !(60..=30 * 24 * 3600).contains(&config.mute_seconds)
        || config.service_label.is_empty()
        || config.service_label.chars().count() > 80
        || config.satisfaction_prompt.trim().is_empty()
        || config.satisfaction_prompt.chars().count() > 500
        || config.service_quality_prompt.trim().is_empty()
        || config.service_quality_prompt.chars().count() > 500
        || config.staff_quality_prompt.trim().is_empty()
        || config.staff_quality_prompt.chars().count() > 500
        || config.report_prompt.trim().is_empty()
        || config.report_prompt.chars().count() > 1000
        || config.private_prompt.trim().is_empty()
        || config.private_prompt.chars().count() > 1000
        || config.overdue_notice_template.trim().is_empty()
        || config.overdue_notice_template.chars().count() > 2000
    {
        return Err(AppError::BadRequest(
            "反馈截止时间、处罚方式或提示模板无效，请检查字段长度与取值".into(),
        ));
    }
    group.settings.service_feedback = config;
    state
        .storage
        .update_group_settings(&group_id, &group.settings)
        .await?;
    Ok(Json(
        json!({"ok":true,"settings":group.settings.service_feedback}),
    ))
}

pub async fn list_reports(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(group_id): Path<String>,
) -> AppResult<Json<Value>> {
    let (group, _) = ensure_group_access(&state, &auth, &group_id).await?;
    let reports = state
        .storage
        .list_service_feedback_reports(&group.bot_id, &group.id, 500)
        .await?;
    let mut items = Vec::with_capacity(reports.len());
    for report in reports {
        let case = state
            .storage
            .get_service_feedback_case(&report.case_id)
            .await?;
        if let Some(case) = case.filter(|c| c.bot_id == group.bot_id && c.group_id == group.id) {
            items.push(json!({"report":report,"case":case}));
        }
    }
    Ok(Json(json!({"ok":true,"reports":items})))
}
