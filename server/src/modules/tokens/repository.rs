use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgPool, Row, postgres::PgRow};
use uuid::Uuid;

use super::{MAX_ACTIVE_TOKENS, TokenIdentity};
use crate::modules::auth::{self, AccountLock};

#[derive(Serialize)]
pub(super) struct ApiToken {
    id: String,
    name: String,
    token_prefix: String,
    last_used_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl FromRow<'_, PgRow> for ApiToken {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            token_prefix: row.try_get("token_prefix")?,
            last_used_at: row.try_get("last_used_at")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

pub(super) struct ActiveTokenLookup {
    pub(super) id: Uuid,
    pub(super) account_id: Uuid,
    pub(super) last_used_at: Option<DateTime<Utc>>,
    pub(super) checked_at: DateTime<Utc>,
}

impl FromRow<'_, PgRow> for ActiveTokenLookup {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            account_id: row.try_get("account_id")?,
            last_used_at: row.try_get("last_used_at")?,
            checked_at: row.try_get("checked_at")?,
        })
    }
}

/// Lists all active (unrevoked) API tokens for an account, newest first.
pub(super) async fn list_active_tokens(
    pool: &PgPool,
    account_id: Uuid,
) -> Result<Vec<ApiToken>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id::text, name, token_prefix, last_used_at, created_at
         FROM api_tokens
         WHERE account_id = $1 AND revoked_at IS NULL
         ORDER BY created_at DESC, id DESC",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
}

/// Inserts a new active API token if the account is below `MAX_ACTIVE_TOKENS`.
pub(super) async fn insert_token(
    connection: &mut PgConnection,
    account_id: Uuid,
    name: &str,
    token_prefix: &str,
    token_hash: &[u8; 32],
) -> Result<Option<ApiToken>, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO api_tokens (account_id, name, token_prefix, token_hash)
         SELECT $1, $2, $3, $4
         WHERE (
             SELECT count(*) FROM api_tokens
             WHERE account_id = $1 AND revoked_at IS NULL
         ) < $5
         RETURNING id::text, name, token_prefix, last_used_at, created_at",
    )
    .bind(account_id)
    .bind(name)
    .bind(token_prefix)
    .bind(token_hash.as_slice())
    .bind(MAX_ACTIVE_TOKENS)
    .fetch_optional(connection)
    .await
}

/// Revokes an active API token owned by `account_id`.
pub(super) async fn revoke_token(
    connection: &mut PgConnection,
    account_id: Uuid,
    token_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE api_tokens
         SET revoked_at = statement_timestamp()
         WHERE account_id = $1 AND id = $2 AND revoked_at IS NULL",
    )
    .bind(account_id)
    .bind(token_id)
    .execute(connection)
    .await?;
    Ok(result.rows_affected() != 0)
}

/// Finds an active API token by its SHA-256 digest using the unique hash index.
pub(super) async fn find_active_token_by_hash(
    pool: &PgPool,
    token_hash: &[u8; 32],
) -> Result<Option<ActiveTokenLookup>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, account_id, last_used_at, statement_timestamp() AS checked_at
         FROM api_tokens
         WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash.as_slice())
    .fetch_optional(pool)
    .await
}

/// Locks the account row (matching account deletion's lock order) and verifies the token is active.
pub(crate) async fn lock_active_token(
    connection: &mut PgConnection,
    identity: TokenIdentity,
    account_lock: AccountLock,
) -> Result<bool, sqlx::Error> {
    if !auth::lock_account(connection, identity.account_id, account_lock).await? {
        return Ok(false);
    }

    let token = sqlx::query_scalar::<_, Uuid>(
        "SELECT id
         FROM api_tokens
         WHERE id = $1 AND account_id = $2 AND revoked_at IS NULL
         FOR SHARE",
    )
    .bind(identity.token_id)
    .bind(identity.account_id)
    .fetch_optional(connection)
    .await?;

    Ok(token.is_some())
}

/// Refreshes `last_used_at` if it is unset or at least five minutes stale.
pub(super) async fn touch_last_used(pool: &PgPool, token_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE api_tokens
         SET last_used_at = statement_timestamp()
         WHERE id = $1
           AND revoked_at IS NULL
           AND (
               last_used_at IS NULL
               OR last_used_at <= statement_timestamp() - interval '5 minutes'
           )",
    )
    .bind(token_id)
    .execute(pool)
    .await?;
    Ok(())
}
