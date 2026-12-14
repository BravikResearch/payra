use sqlx::PgPool;

pub(super) enum WaitlistStatus {
    Pending,
    Approved,
}

/// Checks whether `email` is approved in `beta_access`.
pub(crate) async fn is_email_approved(pool: &PgPool, email: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM beta_access WHERE email = lower($1) AND status = 'approved'
         )",
    )
    .bind(email)
    .fetch_one(pool)
    .await
}

/// Records a beta waitlist request idempotently without mutating an approved/rejected row.
pub(super) async fn upsert_waitlist_request(
    pool: &PgPool,
    email: &str,
    name: Option<&str>,
    note: Option<&str>,
) -> Result<WaitlistStatus, sqlx::Error> {
    let status: String = sqlx::query_scalar(
        "INSERT INTO beta_access (email, name, note, status)
         VALUES ($1, $2, $3, 'pending')
         ON CONFLICT (email) DO UPDATE
         SET name = CASE
                 WHEN beta_access.status = 'pending' THEN COALESCE(EXCLUDED.name, beta_access.name)
                 ELSE beta_access.name
             END,
             note = CASE
                 WHEN beta_access.status = 'pending' THEN COALESCE(EXCLUDED.note, beta_access.note)
                 ELSE beta_access.note
             END
         RETURNING status",
    )
    .bind(email)
    .bind(name)
    .bind(note)
    .fetch_one(pool)
    .await?;

    if status == "approved" {
        Ok(WaitlistStatus::Approved)
    } else {
        Ok(WaitlistStatus::Pending)
    }
}
