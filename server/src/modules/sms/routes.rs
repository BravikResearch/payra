use std::collections::HashSet;

use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use super::{SmsCaller, analytics, credits, jobs, recipients, repository, scheduling};
use crate::{
    modules::auth::{AccessIdentity, AccountLock},
    state::AppState,
};

const MAX_SEND_TIMES: usize = 5;
const MAX_REQUEST_BYTES: usize = 16 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScheduleRequest {
    message: String,
    recipient_ids: Vec<String>,
    send_times: Vec<DateTime<Utc>>,
}

#[derive(Serialize)]
pub(crate) struct ScheduleResponse {
    job_ids: Vec<String>,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

pub(crate) enum ScheduleRejection {
    Invalid(&'static str),
    InactiveSession,
    Unavailable,
    Unconfirmed,
}

impl ScheduleRejection {
    pub(crate) fn error_code(&self) -> &'static str {
        match self {
            Self::Invalid(error) => error,
            Self::InactiveSession => "sms_session_inactive",
            Self::Unavailable => "sms_scheduling_unavailable",
            Self::Unconfirmed => "sms_schedule_unconfirmed",
        }
    }
}

impl From<sqlx::Error> for ScheduleRejection {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl IntoResponse for ScheduleRejection {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::InactiveSession => StatusCode::UNAUTHORIZED,
            Self::Unavailable | Self::Unconfirmed => StatusCode::SERVICE_UNAVAILABLE,
        };
        (
            status,
            Json(ErrorResponse {
                error: self.error_code(),
            }),
        )
            .into_response()
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/sms/analytics", get(analytics::summary))
        .route("/api/sms/credits/balance", get(credits::balance))
        .route(
            "/api/sms/jobs",
            get(jobs::list)
                .post(schedule)
                .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES)),
        )
        .route(
            "/api/sms/jobs/{job_id}",
            patch(jobs::update)
                .delete(jobs::delete)
                .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES)),
        )
        .route(
            "/api/sms/recipients",
            get(recipients::list)
                .post(recipients::save)
                .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES)),
        )
        .route(
            "/api/sms/recipients/{recipient_id}",
            patch(recipients::update)
                .delete(recipients::delete)
                .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES)),
        )
}

/// Validates and atomically schedules SMS jobs to saved contacts with credit reservation.
pub(crate) async fn schedule_for_caller(
    pool: &PgPool,
    caller: SmsCaller,
    request: &ScheduleRequest,
) -> Result<ScheduleResponse, ScheduleRejection> {
    let credits_per_job =
        scheduling::validate_message(&request.message).map_err(ScheduleRejection::Invalid)?;
    let recipient_ids = parse_recipient_ids(&request.recipient_ids)?;
    validate_send_times(&request.send_times)?;
    let total_credits = i32::try_from(recipient_ids.len() * request.send_times.len())
        .ok()
        .and_then(|job_count| job_count.checked_mul(credits_per_job))
        .ok_or(ScheduleRejection::Invalid("too_many_sms_jobs"))?;

    let mut tx = pool.begin().await?;
    if !caller
        .lock_for_write(&mut tx, AccountLock::KeyShare)
        .await?
    {
        return Err(ScheduleRejection::InactiveSession);
    }

    let account_id = caller.account_id();
    let balance = repository::lock_active_credit_balance(&mut tx, account_id).await?;
    // Check after any lock wait so the minute-based cutoff is still current.
    let now = Utc::now();
    if request
        .send_times
        .iter()
        .any(|&time| !scheduling::has_send_lead_time(time, now))
    {
        return Err(ScheduleRejection::Invalid("send_time_too_soon"));
    }
    let balance = balance.ok_or(ScheduleRejection::Invalid("sms_credit_balance_inactive"))?;
    scheduling::validate_credits(
        balance.available_credits,
        balance.expires_at,
        total_credits,
        &request.send_times,
        now,
    )
    .map_err(ScheduleRejection::Invalid)?;

    let job_ids = repository::insert_jobs_with_reservation(
        &mut tx,
        account_id,
        &recipient_ids,
        &request.message,
        &request.send_times,
        repository::CreditReservation {
            balance_id: balance.id,
            credits_per_job,
            total_credits,
        },
    )
    .await?;
    if job_ids.is_empty() {
        return Err(ScheduleRejection::Invalid("invalid_recipient"));
    }
    repository::notify_jobs_changed(&mut tx).await?;
    // A commit error may mean PostgreSQL saved the jobs but its reply was lost.
    tx.commit()
        .await
        .map_err(|_| ScheduleRejection::Unconfirmed)?;

    Ok(ScheduleResponse { job_ids })
}

async fn schedule(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Json(request): Json<ScheduleRequest>,
) -> Result<(StatusCode, Json<ScheduleResponse>), ScheduleRejection> {
    let response = schedule_for_caller(&pool, SmsCaller::Session(identity), &request).await?;
    Ok((StatusCode::CREATED, Json(response)))
}

fn validate_send_times(send_times: &[DateTime<Utc>]) -> Result<(), ScheduleRejection> {
    if !(1..=MAX_SEND_TIMES).contains(&send_times.len()) {
        return Err(ScheduleRejection::Invalid("invalid_send_time_count"));
    }

    let mut seen = HashSet::with_capacity(send_times.len());
    if send_times
        .iter()
        .any(|time| !seen.insert(time.timestamp().div_euclid(60)))
    {
        return Err(ScheduleRejection::Invalid("duplicate_send_time"));
    }

    Ok(())
}

fn parse_recipient_ids(input: &[String]) -> Result<Vec<Uuid>, ScheduleRejection> {
    if input.is_empty() {
        return Err(ScheduleRejection::Invalid("recipients_required"));
    }

    let mut ids = Vec::with_capacity(input.len());
    let mut seen = HashSet::with_capacity(input.len());
    for value in input {
        let id =
            Uuid::parse_str(value).map_err(|_| ScheduleRejection::Invalid("invalid_recipient"))?;
        if !seen.insert(id) {
            return Err(ScheduleRejection::Invalid("duplicate_recipient"));
        }
        ids.push(id);
    }

    Ok(ids)
}
