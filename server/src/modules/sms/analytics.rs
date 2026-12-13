use axum::{
    Extension, Json,
    extract::{Query, State, rejection::QueryRejection},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::repository::{self, AnalyticsSummary};
use crate::modules::auth::AccessIdentity;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Period {
    Today,
    #[default]
    Week,
    Month,
}

impl Period {
    fn days(self) -> i32 {
        match self {
            Self::Today => 1,
            Self::Week => 7,
            Self::Month => 30,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AnalyticsRequest {
    #[serde(default)]
    period: Period,
}

/// Reads daily job counts for `account_id` over the requested period.
pub(crate) async fn get_summary(
    pool: &PgPool,
    account_id: Uuid,
    period: Period,
) -> Result<AnalyticsSummary, sqlx::Error> {
    repository::analytics_summary(pool, account_id, period.days()).await
}

/// Reads daily job counts for the account attached by the access middleware.
pub(super) async fn summary(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    query: Result<Query<AnalyticsRequest>, QueryRejection>,
) -> Result<Json<AnalyticsSummary>, (StatusCode, Json<Value>)> {
    let Query(request) = query.map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_sms_analytics_query" })),
        )
    })?;

    let summary = get_summary(&pool, identity.account_id(), request.period)
        .await
        .map_err(|error| {
            eprintln!("SMS analytics query failed: {error}");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "sms_analytics_unavailable" })),
            )
        })?;
    Ok(Json(summary))
}
