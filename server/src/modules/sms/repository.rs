use std::time::Duration;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::{
    FromRow, PgConnection, PgPool, Postgres, QueryBuilder, Row, postgres::PgRow, types::Json,
};
use uuid::Uuid;

use super::jobs::{JOBS_PER_PAGE, JobList, JobSort, JobStatus, ListedJob};
use crate::modules::auth::AccessIdentity;

const SMS_ANDROID_CLAIM_LOCK: i64 = i64::from_be_bytes(*b"smsclaim");
const MAX_SAVED_RECIPIENTS: i64 = 30;
const SEND_WINDOW_HOURS: i32 = 6;
const ACTIVE_CREDIT_BALANCE_QUERY: &str =
    "SELECT id, available_credits, reserved_credits, expires_at
    FROM sms_credit_balances
    WHERE account_id = $1 AND expires_at > statement_timestamp()
    ORDER BY created_at DESC, id DESC
    LIMIT 1";

pub(super) struct CreditBalance {
    pub(super) id: Uuid,
    pub(super) available_credits: i32,
    pub(super) reserved_credits: i32,
    pub(super) expires_at: DateTime<Utc>,
}

impl FromRow<'_, PgRow> for CreditBalance {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            available_credits: row.try_get("available_credits")?,
            reserved_credits: row.try_get("reserved_credits")?,
            expires_at: row.try_get("expires_at")?,
        })
    }
}

/// Amount to reserve for one batch and the amount attached to each job.
pub(super) struct CreditReservation {
    pub(super) balance_id: Uuid,
    pub(super) credits_per_job: i32,
    pub(super) total_credits: i32,
}

#[derive(Serialize)]
pub(super) struct SavedRecipient {
    id: String,
    phone: String,
    name: Option<String>,
}

impl FromRow<'_, PgRow> for SavedRecipient {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            phone: row.try_get("phone")?,
            name: row.try_get("name")?,
        })
    }
}

pub(super) struct ClaimedJob {
    pub(super) id: Uuid,
    pub(super) attempt: i32,
    pub(super) recipient_phone: String,
    pub(super) message_text: String,
}

impl FromRow<'_, PgRow> for ClaimedJob {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            attempt: row.try_get("attempt")?,
            recipient_phone: row.try_get("recipient_phone")?,
            message_text: row.try_get("message_text")?,
        })
    }
}

pub(super) struct StuckAttempt {
    pub(super) job_id: Uuid,
    pub(super) attempt: i32,
}

impl FromRow<'_, PgRow> for StuckAttempt {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            job_id: row.try_get("job_id")?,
            attempt: row.try_get("attempt_number")?,
        })
    }
}

pub(super) enum AccountLock {
    KeyShare,
    NoKeyUpdate,
}

pub(super) async fn lock_active_session(
    connection: &mut PgConnection,
    identity: AccessIdentity,
    account_lock: AccountLock,
) -> Result<bool, sqlx::Error> {
    // Match account deletion's lock order before taking the session lock.
    let lock_account = match account_lock {
        AccountLock::KeyShare => "SELECT id FROM accounts WHERE id = $1 FOR KEY SHARE",
        AccountLock::NoKeyUpdate => "SELECT id FROM accounts WHERE id = $1 FOR NO KEY UPDATE",
    };
    let account = sqlx::query_scalar::<_, Uuid>(lock_account)
        .bind(identity.account_id())
        .fetch_optional(&mut *connection)
        .await?;

    if account.is_none() {
        return Ok(false);
    }

    let session: Option<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT idle_expires_at, absolute_expires_at
         FROM auth_sessions
         WHERE id = $1 AND account_id = $2
         FOR SHARE",
    )
    .bind(identity.session_id())
    .bind(identity.account_id())
    .fetch_optional(connection)
    .await?;

    let now = Utc::now();
    Ok(session.is_some_and(|(idle, absolute)| idle > now && absolute > now))
}

/// Finds the newest unexpired balance for the account.
pub(super) async fn find_active_credit_balance(
    pool: &PgPool,
    account_id: Uuid,
) -> Result<Option<CreditBalance>, sqlx::Error> {
    sqlx::query_as(ACTIVE_CREDIT_BALANCE_QUERY)
        .bind(account_id)
        .fetch_optional(pool)
        .await
}

/// Locks the active balance until the scheduling transaction ends.
pub(super) async fn lock_active_credit_balance(
    connection: &mut PgConnection,
    account_id: Uuid,
) -> Result<Option<CreditBalance>, sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new(ACTIVE_CREDIT_BALANCE_QUERY);
    query.push(" FOR NO KEY UPDATE");
    query
        .build_query_as()
        .bind(account_id)
        .fetch_optional(connection)
        .await
}

pub(super) async fn lock_job_credit_balance(
    connection: &mut PgConnection,
    balance_id: Uuid,
) -> Result<Option<CreditBalance>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, available_credits, reserved_credits, expires_at FROM sms_credit_balances
         WHERE id = $1 FOR NO KEY UPDATE",
    )
    .bind(balance_id)
    .fetch_optional(connection)
    .await
}

/// A positive delta reserves credits. A negative delta releases them.
pub(super) async fn adjust_reserved_credits(
    connection: &mut PgConnection,
    balance_id: Option<Uuid>,
    delta: i32,
    return_to_available: bool,
) -> Result<(), sqlx::Error> {
    let Some(balance_id) = balance_id.filter(|_| delta != 0) else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE sms_credit_balances
         SET reserved_credits = reserved_credits + $2,
             available_credits = available_credits - CASE
                 WHEN $2 > 0 OR ($3 AND expires_at > clock_timestamp()) THEN $2
                 ELSE 0
             END
         WHERE id = $1",
    )
    .bind(balance_id)
    .bind(delta)
    .bind(return_to_available)
    .execute(connection)
    .await?;
    Ok(())
}

/// Inserts the complete batch and records its credits against the locked balance.
pub(super) async fn insert_jobs_with_reservation(
    connection: &mut PgConnection,
    account_id: Uuid,
    recipient_ids: &[Uuid],
    message: &str,
    send_times: &[DateTime<Utc>],
    reservation: CreditReservation,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "WITH selected_recipients AS (
             SELECT phone FROM sms_recipients
             WHERE account_id = $1 AND id = ANY($2::uuid[])
         ), inserted_jobs AS (
             INSERT INTO sms_jobs (
                 account_id, recipient_phone, message_text, send_at, next_attempt_at, send_by,
                 credit_balance_id, credits_reserved
             )
             SELECT $1, recipient.phone, $3, schedule.send_at, schedule.send_at,
                    schedule.send_at + make_interval(hours => $5), $6, $7
             FROM selected_recipients AS recipient
             CROSS JOIN unnest($4::timestamptz[]) AS schedule(send_at)
             WHERE (SELECT count(*) FROM selected_recipients) = cardinality($2::uuid[])
             RETURNING id
         ), reserved_balance AS (
             UPDATE sms_credit_balances
             SET available_credits = available_credits - $8,
                 reserved_credits = reserved_credits + $8
             WHERE id = $6 AND account_id = $1 AND EXISTS (SELECT 1 FROM inserted_jobs)
             RETURNING id
         )
         SELECT inserted_jobs.id::text FROM inserted_jobs CROSS JOIN reserved_balance",
    )
    .bind(account_id)
    .bind(recipient_ids)
    .bind(message)
    .bind(send_times)
    .bind(SEND_WINDOW_HOURS)
    .bind(reservation.balance_id)
    .bind(reservation.credits_per_job)
    .bind(reservation.total_credits)
    .fetch_all(connection)
    .await
}

/// Reads a page and its exact count with one statement and one snapshot.
pub(super) async fn list_jobs(
    pool: &PgPool,
    account_id: Uuid,
    options: &JobList,
) -> Result<(i64, Vec<ListedJob>), sqlx::Error> {
    // Allow the page to use the history index and fetch a few rows independently
    // of the exact count. Both reads still use the same filters and snapshot.
    let mut query = QueryBuilder::<Postgres>::new(
        "WITH matching AS NOT MATERIALIZED (
             SELECT job.id, job.created_at, job.send_at, job.recipient_phone,
                    job.message_text, contact.name AS recipient_name,
                    CASE WHEN job.status = 'queued' AND job.send_by <= statement_timestamp()
                         THEN 'expired' ELSE job.status END AS status
             FROM sms_jobs AS job
             LEFT JOIN sms_recipients AS contact
                ON contact.account_id = job.account_id AND contact.phone = job.recipient_phone
             WHERE job.account_id = ",
    );
    query
        .push_bind(account_id)
        .push(" AND job.status <> 'cancelled'");
    if let Some(status) = options.status {
        query.push(match status {
            JobStatus::Queued => {
                " AND job.status = 'queued' AND job.send_by > statement_timestamp()"
            }
            JobStatus::Sending => " AND job.status = 'sending'",
            JobStatus::Sent => " AND job.status = 'sent'",
            JobStatus::Failed => " AND job.status = 'failed'",
            JobStatus::Partial => " AND job.status = 'partial'",
            JobStatus::Unknown => " AND job.status = 'unknown'",
            JobStatus::Expired => {
                " AND (job.status = 'expired'
                    OR (job.status = 'queued' AND job.send_by <= statement_timestamp()))"
            }
        });
    }
    if let Some(prefix) = &options.prefix {
        query
            .push(" AND job.recipient_phone LIKE ")
            .push_bind(format!("+88{prefix}%"));
    }
    if let Some(search) = &options.search {
        query
            .push(" AND (job.message_text ILIKE ")
            .push_bind(search.pattern.as_str())
            .push(" ESCAPE '!' OR contact.name ILIKE ")
            .push_bind(search.pattern.as_str())
            .push(" ESCAPE '!'");
        if let Some(phone) = search.phone.as_deref() {
            query
                .push(" OR strpos(job.recipient_phone, ")
                .push_bind(phone)
                .push(") > 0");
        }
        query.push(")");
    }

    let order = match options.sort {
        JobSort::Newest => "created_at DESC, id DESC",
        JobSort::RecipientAsc => {
            "recipient_name IS NULL, lower(recipient_name) ASC, recipient_phone ASC, id ASC"
        }
        JobSort::RecipientDesc => {
            "recipient_name IS NULL, lower(recipient_name) DESC, recipient_phone DESC, id ASC"
        }
        JobSort::ScheduledAtAsc => "send_at ASC, id ASC",
        JobSort::ScheduledAtDesc => "send_at DESC, id DESC",
    };
    query
        .push("), page AS (SELECT * FROM matching ORDER BY ")
        .push(order)
        .push(" LIMIT ")
        .push_bind(JOBS_PER_PAGE)
        .push(" OFFSET ")
        .push_bind(options.offset)
        .push(
            ") SELECT (SELECT count(*) FROM matching),
                      COALESCE((SELECT json_agg(json_build_object(
                          'id', id,
                          'recipient', json_build_object('phone', recipient_phone, 'name', recipient_name),
                          'message', message_text,
                          'send_at', send_at,
                          'status', status
                      ) ORDER BY ",
        )
        .push(order)
        .push(") FROM page), '[]'::json)");

    let (total, Json(jobs)) = query
        .build_query_as::<(i64, Json<Vec<ListedJob>>)>()
        .fetch_one(pool)
        .await?;
    Ok((total, jobs))
}

#[derive(Serialize)]
struct ActivityDay {
    date: NaiveDate,
    sent: i64,
    issues: i64,
}

#[derive(Serialize)]
struct UpcomingDay {
    date: NaiveDate,
    queued: i64,
}

#[derive(Default, Serialize)]
pub(super) struct AnalyticsSummary {
    activity: Vec<ActivityDay>,
    upcoming: Vec<UpcomingDay>,
}

/// Aggregates scheduled dates for the signed-in account in one statement.
pub(super) async fn analytics_summary(
    pool: &PgPool,
    account_id: Uuid,
    history_days: i32,
) -> Result<AnalyticsSummary, sqlx::Error> {
    let rows: Vec<(NaiveDate, bool, i64, i64, i64)> = sqlx::query_as(
        "WITH bounds AS (
             SELECT statement_timestamp() AS now,
                    (statement_timestamp() AT TIME ZONE 'Asia/Dhaka')::date AS today
         ), counts AS (
             SELECT (job.send_at AT TIME ZONE 'Asia/Dhaka')::date AS date,
                    count(*) FILTER (WHERE job.status = 'sent') AS sent,
                    count(*) FILTER (
                        WHERE job.status IN ('failed', 'partial', 'unknown', 'expired')
                           OR (job.status = 'queued' AND job.send_by <= bounds.now)
                    ) AS issues,
                    count(*) FILTER (
                        WHERE job.status = 'queued' AND job.send_by > bounds.now
                    ) AS queued
             FROM sms_jobs AS job
             CROSS JOIN bounds
             WHERE job.account_id = $1
               AND job.send_at >= ((bounds.today + 1 - $2::integer)::timestamp AT TIME ZONE 'Asia/Dhaka')
               AND job.send_at < ((bounds.today + 8)::timestamp AT TIME ZONE 'Asia/Dhaka')
               AND job.status <> 'cancelled'
             GROUP BY 1
         )
         SELECT bounds.today + days.day_offset,
                days.day_offset > 0,
                coalesce(counts.sent, 0),
                coalesce(counts.issues, 0),
                coalesce(counts.queued, 0)
         FROM bounds
         CROSS JOIN generate_series(1 - $2::integer, 7) AS days(day_offset)
         LEFT JOIN counts ON counts.date = bounds.today + days.day_offset
         ORDER BY days.day_offset",
    )
    .bind(account_id)
    .bind(history_days)
    .fetch_all(pool)
    .await?;

    let mut response = AnalyticsSummary::default();
    for (date, upcoming, sent, issues, queued) in rows {
        if upcoming {
            response.upcoming.push(UpcomingDay { date, queued });
        } else {
            response.activity.push(ActivityDay { date, sent, issues });
        }
    }
    Ok(response)
}

pub(super) struct EditableJob {
    pub(super) queued: bool,
    pub(super) send_at: DateTime<Utc>,
    pub(super) send_by: DateTime<Utc>,
    pub(super) credit_balance_id: Option<Uuid>,
    pub(super) credits_reserved: i32,
}

pub(super) async fn lock_job_for_edit(
    connection: &mut PgConnection,
    account_id: Uuid,
    job_id: Uuid,
) -> Result<Option<EditableJob>, sqlx::Error> {
    let job = sqlx::query_as(
        "SELECT status = 'queued', send_at, send_by, credit_balance_id, credits_reserved
         FROM sms_jobs WHERE account_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(account_id)
    .bind(job_id)
    .fetch_optional(connection)
    .await?;
    Ok(job.map(
        |(queued, send_at, send_by, credit_balance_id, credits_reserved)| EditableJob {
            queued,
            send_at,
            send_by,
            credit_balance_id,
            credits_reserved,
        },
    ))
}

/// Applies the edit if the locked job's send window is still open.
pub(super) async fn update_job(
    connection: &mut PgConnection,
    account_id: Uuid,
    job_id: Uuid,
    message: Option<&str>,
    send_at: Option<DateTime<Utc>>,
    reservation_delta: i32,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query(
        "UPDATE sms_jobs
         SET message_text = COALESCE($3, message_text),
             send_at = COALESCE($4, send_at),
             next_attempt_at = COALESCE($4, next_attempt_at),
             send_by = COALESCE($4::timestamptz + make_interval(hours => $5), send_by),
             credits_reserved = credits_reserved + $6
         WHERE account_id = $1 AND id = $2 AND send_by > statement_timestamp()",
    )
    .bind(account_id)
    .bind(job_id)
    .bind(message)
    .bind(send_at)
    .bind(SEND_WINDOW_HOURS)
    .bind(reservation_delta)
    .execute(connection)
    .await?;
    Ok(updated.rows_affected() != 0)
}

pub(super) enum DeleteJob {
    Deleted,
    DeletedQueued,
    Sending,
    NotFound,
}

pub(super) async fn delete_job(
    connection: &mut PgConnection,
    account_id: Uuid,
    job_id: Uuid,
) -> Result<DeleteJob, sqlx::Error> {
    // Read the same locked status for deletion and conflict reporting.
    let (found, was_queued, balance_id, held, refund): (bool, Option<bool>, Option<Uuid>, i32, bool) = sqlx::query_as(
        "WITH target AS (
             SELECT id, status FROM sms_jobs
             WHERE account_id = $1 AND id = $2
             FOR UPDATE
         ), deleted AS (
             DELETE FROM sms_jobs AS job USING target
             WHERE job.id = target.id AND target.status <> 'sending'
             RETURNING target.status = 'queued' AS was_queued,
                       job.credit_balance_id, job.credits_reserved, target.status <> 'sent' AS refund
         )
         SELECT EXISTS (SELECT 1 FROM target), was_queued, credit_balance_id,
                COALESCE(credits_reserved, 0), COALESCE(refund, false)
         FROM (VALUES (1)) AS result LEFT JOIN deleted ON true",
    )
    .bind(account_id)
    .bind(job_id)
    .fetch_one(&mut *connection)
    .await?;
    adjust_reserved_credits(connection, balance_id, -held, refund).await?;

    Ok(match was_queued {
        Some(true) => DeleteJob::DeletedQueued,
        Some(false) => DeleteJob::Deleted,
        None if found => DeleteJob::Sending,
        None => DeleteJob::NotFound,
    })
}

/// Replays an open attempt for `provider_id`, or claims the next due job one at a time.
pub(super) async fn claim_job_for_android(
    pool: &PgPool,
    provider_id: &str,
) -> Result<Option<ClaimedJob>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Serialize concurrent Android /claim retries so the second call replays
    // the open attempt instead of hitting the Android unique index.
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(SMS_ANDROID_CLAIM_LOCK)
        .execute(&mut *tx)
        .await?;

    let job = sqlx::query_as(
        "WITH open_attempt AS (
             SELECT job_id, attempt_number FROM sms_attempts
             WHERE result_status IS NULL AND provider_id = $1
         ), claimed_job AS (
             UPDATE sms_jobs
             SET status = 'sending'
             WHERE id = (
                 SELECT id FROM sms_jobs
                 WHERE status = 'queued'
                   AND next_attempt_at <= statement_timestamp()
                   AND send_by > statement_timestamp()
                   AND NOT EXISTS (SELECT 1 FROM open_attempt)
                 ORDER BY next_attempt_at, id
                 LIMIT 1
                 FOR UPDATE SKIP LOCKED
             )
             RETURNING id, recipient_phone, message_text
         ), recorded_attempt AS (
             INSERT INTO sms_attempts AS attempt (job_id, attempt_number, provider_id, claimed_at)
             SELECT id, 1, $1, statement_timestamp() FROM claimed_job
             ON CONFLICT (job_id) DO UPDATE
             SET attempt_number = attempt.attempt_number + 1,
                 provider_id = EXCLUDED.provider_id,
                 provider_ref = NULL,
                 provider_error = NULL,
                 claimed_at = EXCLUDED.claimed_at,
                 result_status = NULL
             RETURNING job_id, attempt_number
         )
         SELECT job.id, attempt.attempt_number AS attempt,
                job.recipient_phone, job.message_text
         FROM open_attempt AS attempt
         JOIN sms_jobs AS job ON job.id = attempt.job_id
         UNION ALL
         SELECT job.id, attempt.attempt_number, job.recipient_phone, job.message_text
         FROM recorded_attempt AS attempt
         JOIN claimed_job AS job ON job.id = attempt.job_id",
    )
    .bind(provider_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(job)
}

/// Claims up to `limit` due jobs in one atomic statement for parallel HTTP dispatch.
pub(super) async fn claim_jobs_for_provider(
    pool: &PgPool,
    provider_id: &str,
    limit: u32,
) -> Result<Vec<ClaimedJob>, sqlx::Error> {
    if limit == 0 {
        return Ok(Vec::new());
    }

    sqlx::query_as(
        "WITH due AS (
             SELECT id FROM sms_jobs
             WHERE status = 'queued'
               AND next_attempt_at <= statement_timestamp()
               AND send_by > statement_timestamp()
             ORDER BY next_attempt_at, id
             LIMIT $2
             FOR UPDATE SKIP LOCKED
         ), claimed_jobs AS (
             UPDATE sms_jobs AS job
             SET status = 'sending'
             FROM due
             WHERE job.id = due.id
             RETURNING job.id, job.recipient_phone, job.message_text
         ), recorded_attempts AS (
             INSERT INTO sms_attempts AS attempt (job_id, attempt_number, provider_id, claimed_at)
             SELECT id, 1, $1, statement_timestamp() FROM claimed_jobs
             ON CONFLICT (job_id) DO UPDATE
             SET attempt_number = attempt.attempt_number + 1,
                 provider_id = EXCLUDED.provider_id,
                 provider_ref = NULL,
                 provider_error = NULL,
                 claimed_at = EXCLUDED.claimed_at,
                 result_status = NULL
             RETURNING job_id, attempt_number
         )
         SELECT job.id, attempt.attempt_number AS attempt,
                job.recipient_phone, job.message_text
         FROM recorded_attempts AS attempt
         JOIN claimed_jobs AS job ON job.id = attempt.job_id",
    )
    .bind(provider_id)
    .bind(i64::from(limit))
    .fetch_all(pool)
    .await
}

/// Reports whether `provider_id` has an open Android attempt or any due queued job.
pub(super) async fn has_android_claimable_work(
    pool: &PgPool,
    provider_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM sms_attempts
             WHERE result_status IS NULL AND provider_id = $1
         )
         OR EXISTS (
             SELECT 1 FROM sms_jobs
             WHERE status = 'queued'
               AND next_attempt_at <= statement_timestamp()
               AND send_by > statement_timestamp()
         )",
    )
    .bind(provider_id)
    .fetch_one(pool)
    .await
}

/// Finds open non-Android attempts that have exceeded `timeout` on PostgreSQL's clock.
pub(super) async fn find_stuck_http_attempts(
    pool: &PgPool,
    timeout: Duration,
) -> Result<Vec<StuckAttempt>, sqlx::Error> {
    sqlx::query_as(
        "SELECT job_id, attempt_number
         FROM sms_attempts
         WHERE result_status IS NULL
           AND provider_id NOT LIKE 'android%'
           AND claimed_at <= statement_timestamp() - make_interval(secs => $1)
         ORDER BY claimed_at, job_id
         LIMIT 100",
    )
    .bind(timeout.as_secs_f64())
    .fetch_all(pool)
    .await
}

pub(super) async fn notify_jobs_changed(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("NOTIFY sms_jobs_changed")
        .execute(connection)
        .await?;
    Ok(())
}

pub(super) async fn list_recipients(
    pool: &PgPool,
    account_id: Uuid,
) -> Result<Vec<SavedRecipient>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id::text, phone, name FROM sms_recipients
         WHERE account_id = $1
         ORDER BY phone",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
}

pub(super) async fn insert_recipient(
    connection: &mut PgConnection,
    account_id: Uuid,
    phone: &str,
    name: Option<&str>,
) -> Result<Option<SavedRecipient>, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO sms_recipients (account_id, phone, name)
         SELECT $1, $2, $3
         WHERE (SELECT count(*) FROM sms_recipients WHERE account_id = $1) < $4
         ON CONFLICT (account_id, phone) DO NOTHING
         RETURNING id::text, phone, name",
    )
    .bind(account_id)
    .bind(phone)
    .bind(name)
    .bind(MAX_SAVED_RECIPIENTS)
    .fetch_optional(connection)
    .await
}

pub(super) async fn find_recipient(
    connection: &mut PgConnection,
    account_id: Uuid,
    phone: &str,
) -> Result<Option<SavedRecipient>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id::text, phone, name FROM sms_recipients
         WHERE account_id = $1 AND phone = $2",
    )
    .bind(account_id)
    .bind(phone)
    .fetch_optional(connection)
    .await
}

pub(super) async fn update_recipient(
    connection: &mut PgConnection,
    account_id: Uuid,
    recipient_id: Uuid,
    phone: Option<&str>,
    name: Option<Option<&str>>,
) -> Result<Option<SavedRecipient>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE sms_recipients
         SET phone = COALESCE($3, phone),
             name = CASE WHEN $4 THEN $5 ELSE name END
         WHERE account_id = $1 AND id = $2
         RETURNING id::text, phone, name",
    )
    .bind(account_id)
    .bind(recipient_id)
    .bind(phone)
    .bind(name.is_some())
    .bind(name.flatten())
    .fetch_optional(connection)
    .await
}

pub(super) async fn delete_recipient(
    connection: &mut PgConnection,
    account_id: Uuid,
    recipient_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("DELETE FROM sms_recipients WHERE account_id = $1 AND id = $2")
        .bind(account_id)
        .bind(recipient_id)
        .execute(connection)
        .await?;
    Ok(result.rows_affected() != 0)
}
