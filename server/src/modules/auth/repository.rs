use chrono::{DateTime, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{
    PgConnection, PgPool, Row,
    types::{Json, Uuid},
};

use super::tokens::AccessIdentity;
use crate::config::StarterCreditsConfig;

pub(crate) enum AccountLock {
    KeyShare,
    NoKeyUpdate,
}

/// Locks the account row to serialize writes against account deletion.
pub(crate) async fn lock_account(
    connection: &mut PgConnection,
    account_id: Uuid,
    account_lock: AccountLock,
) -> Result<bool, sqlx::Error> {
    let lock_account = match account_lock {
        AccountLock::KeyShare => "SELECT id FROM accounts WHERE id = $1 FOR KEY SHARE",
        AccountLock::NoKeyUpdate => "SELECT id FROM accounts WHERE id = $1 FOR NO KEY UPDATE",
    };
    let account = sqlx::query_scalar::<_, Uuid>(lock_account)
        .bind(account_id)
        .fetch_optional(connection)
        .await?;

    Ok(account.is_some())
}

/// Locks the account row (matching account deletion's lock order) and verifies the session is active.
pub(crate) async fn lock_active_session(
    connection: &mut PgConnection,
    identity: AccessIdentity,
    account_lock: AccountLock,
) -> Result<bool, sqlx::Error> {
    if !lock_account(connection, identity.account_id(), account_lock).await? {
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

pub(super) struct CreatedSession {
    pub(super) id: Uuid,
    pub(super) refresh_counter: i64,
    pub(super) idle_expires_at: DateTime<Utc>,
    pub(super) absolute_expires_at: DateTime<Utc>,
}

pub(super) struct LockedSession {
    pub(super) id: Uuid,
    pub(super) account_id: Uuid,
    pub(super) browser_public_key: Value,
    pub(super) refresh_counter: i64,
    pub(super) idle_expires_at: DateTime<Utc>,
    pub(super) absolute_expires_at: DateTime<Utc>,
}

pub(super) struct GoogleAccountProfile<'a> {
    pub(super) google_sub: &'a str,
    pub(super) email: &'a str,
    pub(super) name: &'a str,
    pub(super) avatar_url: &'a str,
    pub(super) cover_urls: &'a [String],
}

pub(super) async fn find_or_create_google_account(
    pool: &PgPool,
    profile: &GoogleAccountProfile<'_>,
    starter_credits: StarterCreditsConfig,
) -> Result<Uuid, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let account_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO accounts (google_sub, email, name, avatar_url, cover_url)
         VALUES ($1, $2, $3, $4,
            (
                SELECT url
                FROM unnest ($5::text[]) AS presets(url)
                ORDER BY random() LIMIT 1
            )
         )
         ON CONFLICT (google_sub) DO UPDATE
         SET email = EXCLUDED.email
         RETURNING id",
    )
    .bind(profile.google_sub)
    .bind(profile.email)
    .bind(profile.name)
    .bind(profile.avatar_url)
    .bind(profile.cover_urls)
    .fetch_one(&mut *tx)
    .await?;

    if starter_credits.credits > 0 {
        let google_sub_hash: [u8; 32] = Sha256::digest(profile.google_sub.as_bytes()).into();
        let claimed = sqlx::query_scalar::<_, i32>(
            "INSERT INTO starter_credit_claims (google_sub_hash)
             VALUES ($1)
             ON CONFLICT (google_sub_hash) DO NOTHING
             RETURNING 1",
        )
        .bind(google_sub_hash.as_slice())
        .fetch_optional(&mut *tx)
        .await?;

        if claimed.is_some() {
            sqlx::query(
                "INSERT INTO sms_credit_balances (
                    account_id,
                    available_credits,
                    reserved_credits,
                    expires_at
                 )
                 SELECT $1, $2, 0, now() + make_interval(days => $3)
                 WHERE NOT EXISTS (
                     SELECT 1
                     FROM sms_credit_balances
                     WHERE account_id = $1 AND expires_at > now()
                 )",
            )
            .bind(account_id)
            .bind(starter_credits.credits)
            .bind(starter_credits.validity_days)
            .execute(&mut *tx)
            .await?;
        }
    }

    tx.commit().await?;
    Ok(account_id)
}

pub(super) async fn create_session(
    pool: &PgPool,
    account_id: Uuid,
    browser_public_key: &Value,
) -> Result<CreatedSession, sqlx::Error> {
    let row = sqlx::query(
        "INSERT INTO auth_sessions (account_id, browser_public_key)
         VALUES ($1, $2)
         RETURNING id, refresh_counter, idle_expires_at, absolute_expires_at",
    )
    .bind(account_id)
    .bind(Json(browser_public_key))
    .fetch_one(pool)
    .await?;

    Ok(CreatedSession {
        id: row.try_get("id")?,
        refresh_counter: row.try_get("refresh_counter")?,
        idle_expires_at: row.try_get("idle_expires_at")?,
        absolute_expires_at: row.try_get("absolute_expires_at")?,
    })
}

pub(super) async fn lock_session(
    connection: &mut PgConnection,
    session_id: Uuid,
) -> Result<Option<LockedSession>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT id, account_id, browser_public_key, refresh_counter,
                idle_expires_at, absolute_expires_at
         FROM auth_sessions WHERE id = $1 FOR UPDATE",
    )
    .bind(session_id)
    .fetch_optional(connection)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(LockedSession {
        id: row.try_get("id")?,
        account_id: row.try_get("account_id")?,
        browser_public_key: row.try_get("browser_public_key")?,
        refresh_counter: row.try_get("refresh_counter")?,
        idle_expires_at: row.try_get("idle_expires_at")?,
        absolute_expires_at: row.try_get("absolute_expires_at")?,
    }))
}

pub(super) async fn rotate_session(
    connection: &mut PgConnection,
    session_id: Uuid,
    next_counter: i64,
) -> Result<CreatedSession, sqlx::Error> {
    let row = sqlx::query(
        "UPDATE auth_sessions
         SET refresh_counter = $2,
             idle_expires_at = LEAST(
                 clock_timestamp() + INTERVAL '30 days', absolute_expires_at
             )
         WHERE id = $1
         RETURNING id, refresh_counter, idle_expires_at, absolute_expires_at",
    )
    .bind(session_id)
    .bind(next_counter)
    .fetch_one(connection)
    .await?;

    Ok(CreatedSession {
        id: row.try_get("id")?,
        refresh_counter: row.try_get("refresh_counter")?,
        idle_expires_at: row.try_get("idle_expires_at")?,
        absolute_expires_at: row.try_get("absolute_expires_at")?,
    })
}

pub(super) async fn delete_session(
    connection: &mut PgConnection,
    session_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM auth_sessions WHERE id = $1")
        .bind(session_id)
        .execute(connection)
        .await?;
    Ok(())
}
