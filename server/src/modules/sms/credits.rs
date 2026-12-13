use axum::{Extension, Json, extract::State, http::StatusCode, response::IntoResponse};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::repository;
use crate::modules::auth::AccessIdentity;

#[derive(Default, Serialize)]
pub(crate) struct CreditBalanceResponse {
    available_credits: i32,
    reserved_credits: i32,
    expires_at: Option<DateTime<Utc>>,
}

/// Returns the account's active spendable credit balance, or zeros when none is active.
pub(crate) async fn get_balance(
    pool: &PgPool,
    account_id: Uuid,
) -> Result<CreditBalanceResponse, sqlx::Error> {
    let balance = repository::find_active_credit_balance(pool, account_id).await?;
    Ok(balance
        .map(|balance| CreditBalanceResponse {
            available_credits: balance.available_credits,
            reserved_credits: balance.reserved_credits,
            expires_at: Some(balance.expires_at),
        })
        .unwrap_or_default())
}

/// Returns the signed-in account's spendable balance and its expiry.
pub(super) async fn balance(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let balance = get_balance(&pool, identity.account_id())
        .await
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({ "error": "sms_credit_balance_unavailable" })),
            )
        })?;
    Ok(Json(balance))
}
