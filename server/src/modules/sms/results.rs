use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::repository::{adjust_reserved_credits, find_stuck_http_attempts, notify_jobs_changed};

const MAX_ATTEMPTS: i32 = 2;
const RETRY_DELAY: TimeDelta = TimeDelta::minutes(15);

#[derive(Clone, Copy)]
pub(super) enum Outcome {
    Sent,
    Failed,
    Rejected,
    Partial,
    Unknown,
}

impl Outcome {
    fn db_status(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Failed | Self::Rejected => "failed",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }

    fn allows_retry(self) -> bool {
        matches!(self, Self::Failed | Self::Partial | Self::Unknown)
    }
}

pub(super) struct AttemptResult<'a> {
    pub(super) outcome: Outcome,
    pub(super) provider_ref: Option<&'a str>,
    pub(super) provider_error: Option<&'a str>,
}

pub(super) enum ResultRecord {
    Acknowledged,
    NotFound,
    Conflict,
}

/// Settles one SMS attempt, scheduling a retry or finalizing credits atomically.
pub(super) async fn record_result(
    pool: &PgPool,
    job_id: Uuid,
    attempt: i32,
    result: AttemptResult<'_>,
) -> Result<ResultRecord, sqlx::Error> {
    let mut tx = pool.begin().await?;

    let assignment = sqlx::query(
        "SELECT attempt.attempt_number, attempt.result_status, job.status = 'sending' AS is_sending,
                job.next_attempt_at, job.send_by, job.credit_balance_id, job.credits_reserved,
                clock_timestamp() AS checked_at
         FROM sms_jobs AS job
         LEFT JOIN sms_attempts AS attempt ON attempt.job_id = job.id
         WHERE job.id = $1
         FOR UPDATE OF job",
    )
    .bind(job_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(assignment) = assignment else {
        // A browser delete can win after a result was saved but before the sender got its ACK.
        return Ok(ResultRecord::Acknowledged);
    };
    let Some(current_attempt) = assignment.try_get::<Option<i32>, _>("attempt_number")? else {
        return Ok(ResultRecord::NotFound);
    };
    if attempt != current_attempt {
        return Ok(ResultRecord::Conflict);
    }

    let status = result.outcome.db_status();
    match assignment.try_get::<Option<&str>, _>("result_status")? {
        Some(saved) if saved == status => return Ok(ResultRecord::Acknowledged),
        Some(_) => return Ok(ResultRecord::Conflict),
        None if !assignment.try_get::<bool, _>("is_sending")? => {
            return Ok(ResultRecord::Conflict);
        }
        None => {}
    }

    let checked_at: DateTime<Utc> = assignment.try_get("checked_at")?;
    let previous_due_at: DateTime<Utc> = assignment.try_get("next_attempt_at")?;
    let send_by: DateTime<Utc> = assignment.try_get("send_by")?;
    let retry_at = (checked_at + RETRY_DELAY).max(previous_due_at);
    let sent = matches!(result.outcome, Outcome::Sent);
    let next_attempt_at =
        (result.outcome.allows_retry() && attempt < MAX_ATTEMPTS && retry_at < send_by)
            .then_some(retry_at);

    sqlx::query(
        "WITH recorded_result AS (
             UPDATE sms_attempts
             SET result_status = $2,
                 provider_ref = $3,
                 provider_error = $4
             WHERE job_id = $1
             RETURNING job_id
         )
         UPDATE sms_jobs AS job
         SET status = CASE WHEN $5::timestamptz IS NULL THEN $2 ELSE 'queued' END,
             next_attempt_at = COALESCE($5, job.next_attempt_at),
             credits_reserved = CASE WHEN $5 IS NULL THEN 0 ELSE job.credits_reserved END
         FROM recorded_result
         WHERE job.id = recorded_result.job_id",
    )
    .bind(job_id)
    .bind(status)
    .bind(result.provider_ref)
    .bind(result.provider_error)
    .bind(next_attempt_at)
    .execute(&mut *tx)
    .await?;

    if next_attempt_at.is_some() {
        notify_jobs_changed(&mut tx).await?;
    } else {
        adjust_reserved_credits(
            &mut tx,
            assignment.try_get("credit_balance_id")?,
            -assignment.try_get::<i32, _>("credits_reserved")?,
            !sent,
        )
        .await?;
    }

    tx.commit().await?;
    Ok(ResultRecord::Acknowledged)
}

/// Settles open HTTP attempts older than `timeout` as `Unknown` so crashed sends recover.
///
/// # Errors
/// Returns an error if querying or settling stuck attempts in PostgreSQL fails.
pub async fn recover_stuck_attempts(
    pool: &PgPool,
    timeout: Duration,
) -> Result<usize, sqlx::Error> {
    let stuck_attempts = find_stuck_http_attempts(pool, timeout).await?;
    let mut recovered = 0;

    for attempt in stuck_attempts {
        let recorded = record_result(
            pool,
            attempt.job_id,
            attempt.attempt,
            AttemptResult {
                outcome: Outcome::Unknown,
                provider_ref: None,
                provider_error: Some("attempt_timed_out"),
            },
        )
        .await?;

        if matches!(recorded, ResultRecord::Acknowledged) {
            recovered += 1;
        }
    }

    Ok(recovered)
}
