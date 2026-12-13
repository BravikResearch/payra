use std::num::NonZeroU32;

use axum::{
    Extension, Json,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::{StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    SmsCaller,
    phone::compact_phone,
    repository::{self, DeleteJob},
    scheduling,
};
use crate::modules::auth::{AccessIdentity, AccountLock};

/// Fixed page size used by the Messages list.
pub(super) const JOBS_PER_PAGE: i64 = 10;

/// Statuses shown to the account owner, including expiry derived at read time.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum JobStatus {
    Queued,
    Sending,
    Sent,
    Failed,
    Partial,
    Unknown,
    Expired,
}

/// Supported orders for Messages table headers.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum JobSort {
    #[default]
    Newest,
    RecipientAsc,
    RecipientDesc,
    ScheduledAtAsc,
    ScheduledAtDesc,
}

/// URL parameters for an account-scoped page of jobs.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JobListRequest {
    page: Option<NonZeroU32>,
    q: Option<String>,
    status: Option<JobStatus>,
    prefix: Option<String>,
    #[serde(default)]
    sort: JobSort,
}

/// Validated filters and offset for one page.
pub(super) struct JobList {
    pub(super) search: Option<JobSearch>,
    pub(super) status: Option<JobStatus>,
    pub(super) prefix: Option<String>,
    pub(super) sort: JobSort,
    pub(super) offset: i64,
}

pub(super) struct JobSearch {
    pub(super) pattern: String,
    pub(super) phone: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct JobRecipient {
    phone: String,
    name: Option<String>,
}

/// A job projected for Messages, without gateway assignment details.
#[derive(Deserialize, Serialize)]
pub(super) struct ListedJob {
    id: String,
    recipient: JobRecipient,
    message: String,
    send_at: String,
    status: JobStatus,
}

/// Exact total and requested rows from the same database snapshot.
#[derive(Serialize)]
pub(crate) struct JobListResponse {
    page: u32,
    total: i64,
    jobs: Vec<ListedJob>,
}

/// Failures from the Messages read endpoint.
pub(crate) enum JobListRejection {
    InvalidQuery,
    Unavailable,
}

impl JobListRejection {
    pub(crate) fn error_code(&self) -> &'static str {
        match self {
            Self::InvalidQuery => "invalid_sms_jobs_query",
            Self::Unavailable => "sms_jobs_unavailable",
        }
    }
}

impl IntoResponse for JobListRejection {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidQuery => StatusCode::BAD_REQUEST,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        };
        (
            status,
            Json(serde_json::json!({ "error": self.error_code() })),
        )
            .into_response()
    }
}

/// Lists one validated page of jobs owned by `account_id`.
pub(crate) async fn list_for_account(
    pool: &PgPool,
    account_id: Uuid,
    input: JobListRequest,
) -> Result<JobListResponse, JobListRejection> {
    let page = input.page.map_or(1, NonZeroU32::get);
    let search = input.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if search.is_some_and(|q| q.contains('\0') || q.chars().count() > 1_000)
        || input
            .prefix
            .as_deref()
            .is_some_and(|prefix| !matches!(prefix.as_bytes(), [b'0', b'1', b'3'..=b'9']))
    {
        return Err(JobListRejection::InvalidQuery);
    }

    let options = JobList {
        search: search.map(|text| JobSearch {
            pattern: substring_pattern(text),
            phone: phone_substring(text),
        }),
        status: input.status,
        prefix: input.prefix,
        sort: input.sort,
        offset: i64::from(page - 1) * JOBS_PER_PAGE,
    };
    let (total, jobs) = repository::list_jobs(pool, account_id, &options)
        .await
        .map_err(|_| JobListRejection::Unavailable)?;
    Ok(JobListResponse { page, total, jobs })
}

/// Lists jobs owned by the account verified by the access middleware.
pub(super) async fn list(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    query: Result<Query<JobListRequest>, QueryRejection>,
) -> Result<impl IntoResponse, JobListRejection> {
    let Query(input) = query.map_err(|_| JobListRejection::InvalidQuery)?;
    let response = list_for_account(&pool, identity.account_id(), input).await?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(response)))
}

pub(crate) enum JobWriteRejection {
    InvalidId,
    Invalid(&'static str),
    InactiveSession,
    NotFound,
    Sending,
    NotQueued,
    Unavailable(&'static str),
}

impl JobWriteRejection {
    pub(crate) fn error_code(&self) -> &'static str {
        match self {
            Self::InvalidId => "invalid_sms_job_id",
            Self::Invalid(error) | Self::Unavailable(error) => error,
            Self::InactiveSession => "sms_session_inactive",
            Self::NotFound => "sms_job_not_found",
            Self::Sending => "sms_job_sending",
            Self::NotQueued => "sms_job_not_queued",
        }
    }
}

impl IntoResponse for JobWriteRejection {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidId => StatusCode::BAD_REQUEST,
            Self::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::InactiveSession => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Sending | Self::NotQueued => StatusCode::CONFLICT,
            Self::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
        };
        (
            status,
            Json(serde_json::json!({ "error": self.error_code() })),
        )
            .into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateJobRequest {
    pub(crate) message: Option<String>,
    pub(crate) send_at: Option<DateTime<Utc>>,
}

/// Updates the message or schedule of an owned job that is still in the queue.
pub(crate) async fn update_for_caller(
    pool: &PgPool,
    caller: SmsCaller,
    job_id: &str,
    request: UpdateJobRequest,
) -> Result<(), JobWriteRejection> {
    let job_id = Uuid::parse_str(job_id).map_err(|_| JobWriteRejection::InvalidId)?;
    let message = request.message.as_deref();
    let message_parts = message
        .map(scheduling::validate_message)
        .transpose()
        .map_err(JobWriteRejection::Invalid)?;
    if message_parts.is_none() && request.send_at.is_none() {
        return Err(JobWriteRejection::Invalid("empty_sms_job_update"));
    }

    let unavailable = |_| JobWriteRejection::Unavailable("sms_job_edit_unavailable");
    let mut tx = begin_job_write(pool, caller, unavailable).await?;
    let account_id = caller.account_id();
    let job = repository::lock_job_for_edit(&mut tx, account_id, job_id)
        .await
        .map_err(unavailable)?
        .ok_or(JobWriteRejection::NotFound)?;
    if !job.queued || job.send_by <= Utc::now() {
        return Err(JobWriteRejection::NotQueued);
    }

    let new_send_at = request.send_at.filter(|time| *time != job.send_at);
    // Jobs scheduled before credits were introduced have no balance to adjust.
    let reservation_delta = message_parts
        .filter(|_| job.credit_balance_id.is_some())
        .map_or(0, |parts| parts - job.credits_reserved);
    let credit_check_time = new_send_at.or((reservation_delta > 0).then_some(job.send_at));
    let balance = load_edit_balance(
        &mut tx,
        account_id,
        job.credit_balance_id,
        credit_check_time,
    )
    .await
    .map_err(unavailable)?;

    validate_job_edit(
        job.send_by,
        new_send_at,
        credit_check_time,
        reservation_delta,
        balance.as_ref(),
    )?;

    repository::adjust_reserved_credits(&mut tx, job.credit_balance_id, reservation_delta, true)
        .await
        .map_err(unavailable)?;
    let updated = repository::update_job(
        &mut tx,
        account_id,
        job_id,
        message,
        new_send_at,
        reservation_delta,
    )
    .await
    .map_err(unavailable)?;
    if !updated {
        return Err(JobWriteRejection::NotQueued);
    }
    if new_send_at.is_some() {
        repository::notify_jobs_changed(&mut tx)
            .await
            .map_err(unavailable)?;
    }
    tx.commit().await.map_err(unavailable)?;

    Ok(())
}

/// Permanently removes an owned job while no provider is actively sending it.
pub(crate) async fn delete_for_caller(
    pool: &PgPool,
    caller: SmsCaller,
    job_id: &str,
) -> Result<(), JobWriteRejection> {
    let job_id = Uuid::parse_str(job_id).map_err(|_| JobWriteRejection::InvalidId)?;
    let unavailable = |_| JobWriteRejection::Unavailable("sms_job_delete_unavailable");
    let mut tx = begin_job_write(pool, caller, unavailable).await?;
    match repository::delete_job(&mut tx, caller.account_id(), job_id)
        .await
        .map_err(unavailable)?
    {
        DeleteJob::DeletedQueued => repository::notify_jobs_changed(&mut tx)
            .await
            .map_err(unavailable)?,
        DeleteJob::Deleted => {}
        DeleteJob::NotFound => return Err(JobWriteRejection::NotFound),
        DeleteJob::Sending => return Err(JobWriteRejection::Sending),
    }
    tx.commit().await.map_err(unavailable)?;

    Ok(())
}

/// Updates the message or schedule of an owned job that is still in the queue.
pub(super) async fn update(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Path(job_id): Path<String>,
    Json(request): Json<UpdateJobRequest>,
) -> Result<StatusCode, JobWriteRejection> {
    update_for_caller(&pool, SmsCaller::Session(identity), &job_id, request).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Permanently removes an owned job while the gateway is not sending it.
pub(super) async fn delete(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Path(job_id): Path<String>,
) -> Result<StatusCode, JobWriteRejection> {
    delete_for_caller(&pool, SmsCaller::Session(identity), &job_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn validate_job_edit(
    send_by: DateTime<Utc>,
    new_send_at: Option<DateTime<Utc>>,
    credit_check_time: Option<DateTime<Utc>>,
    reservation_delta: i32,
    balance: Option<&repository::CreditBalance>,
) -> Result<(), JobWriteRejection> {
    let now = Utc::now();
    if send_by <= now {
        return Err(JobWriteRejection::NotQueued);
    }
    if new_send_at.is_some_and(|time| !scheduling::has_send_lead_time(time, now)) {
        return Err(JobWriteRejection::Invalid("send_time_too_soon"));
    }
    if let Some(send_at) = credit_check_time {
        let balance = balance.ok_or(JobWriteRejection::Invalid("sms_credit_balance_inactive"))?;
        scheduling::validate_credits(
            balance.available_credits,
            balance.expires_at,
            reservation_delta,
            &[send_at],
            now,
        )
        .map_err(JobWriteRejection::Invalid)?;
    }
    Ok(())
}

async fn load_edit_balance(
    tx: &mut Transaction<'_, Postgres>,
    account_id: Uuid,
    credit_balance_id: Option<Uuid>,
    credit_check_time: Option<DateTime<Utc>>,
) -> Result<Option<repository::CreditBalance>, sqlx::Error> {
    if credit_check_time.is_none() {
        return Ok(None);
    }
    match credit_balance_id {
        Some(id) => repository::lock_job_credit_balance(tx, id).await,
        None => repository::lock_active_credit_balance(tx, account_id).await,
    }
}

async fn begin_job_write(
    pool: &PgPool,
    caller: SmsCaller,
    unavailable: fn(sqlx::Error) -> JobWriteRejection,
) -> Result<Transaction<'_, Postgres>, JobWriteRejection> {
    let mut tx = pool.begin().await.map_err(unavailable)?;
    if !caller
        .lock_for_write(&mut tx, AccountLock::KeyShare)
        .await
        .map_err(unavailable)?
    {
        return Err(JobWriteRejection::InactiveSession);
    }
    Ok(tx)
}

fn substring_pattern(search: &str) -> String {
    let mut pattern = String::with_capacity(search.len() + 2);
    pattern.push('%');
    for ch in search.chars() {
        if matches!(ch, '%' | '_' | '!') {
            pattern.push('!');
        }
        pattern.push(ch);
    }
    pattern.push('%');
    pattern
}

fn phone_substring(search: &str) -> Option<String> {
    let mut phone = compact_phone(search);
    let digits = phone.strip_prefix('+').unwrap_or(&phone);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if phone.starts_with("8801") {
        phone.insert(0, '+');
    }
    Some(phone)
}
