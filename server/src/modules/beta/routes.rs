use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use super::repository::{self, WaitlistStatus};
use crate::state::AppState;

const MAX_REQUEST_BYTES: usize = 4 * 1024;
const MAX_EMAIL_CHARS: usize = 254;
const MAX_NAME_CHARS: usize = 80;
const MAX_NOTE_CHARS: usize = 500;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WaitlistRequest {
    email: String,
    name: Option<String>,
    note: Option<String>,
}

#[derive(Serialize)]
struct WaitlistResponse {
    status: &'static str,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

enum WaitlistRejection {
    Invalid(&'static str),
    Unavailable,
}

impl From<sqlx::Error> for WaitlistRejection {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl IntoResponse for WaitlistRejection {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::Invalid(error) => (StatusCode::UNPROCESSABLE_ENTITY, error),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "beta_waitlist_unavailable"),
        };
        (status, Json(ErrorResponse { error })).into_response()
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/beta/waitlist",
        post(join_waitlist).layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES)),
    )
}

async fn join_waitlist(
    State(pool): State<PgPool>,
    Json(request): Json<WaitlistRequest>,
) -> Result<impl IntoResponse, WaitlistRejection> {
    let email = normalize_email(&request.email)?;
    let name = normalize_name(request.name.as_deref())?;
    let note = normalize_note(request.note.as_deref())?;

    let status = repository::upsert_waitlist_request(&pool, &email, name, note).await?;
    let label = match status {
        WaitlistStatus::Approved => "approved",
        WaitlistStatus::Pending => "pending",
    };

    Ok((
        StatusCode::OK,
        [(CACHE_CONTROL, "no-store")],
        Json(WaitlistResponse { status: label }),
    ))
}

fn normalize_email(input: &str) -> Result<String, WaitlistRejection> {
    let normalized = input.trim().to_lowercase();
    if normalized.len() < 3
        || normalized.len() > MAX_EMAIL_CHARS
        || normalized
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(WaitlistRejection::Invalid("invalid_waitlist_email"));
    }

    let Some((local, domain)) = normalized.split_once('@') else {
        return Err(WaitlistRejection::Invalid("invalid_waitlist_email"));
    };
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err(WaitlistRejection::Invalid("invalid_waitlist_email"));
    }

    Ok(normalized)
}

fn normalize_name(input: Option<&str>) -> Result<Option<&str>, WaitlistRejection> {
    let Some(trimmed) = input.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if trimmed.chars().count() > MAX_NAME_CHARS || trimmed.chars().any(char::is_control) {
        return Err(WaitlistRejection::Invalid("invalid_waitlist_name"));
    }
    Ok(Some(trimmed))
}

fn normalize_note(input: Option<&str>) -> Result<Option<&str>, WaitlistRejection> {
    let Some(trimmed) = input.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if trimmed.chars().count() > MAX_NOTE_CHARS
        || trimmed
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\r')
    {
        return Err(WaitlistRejection::Invalid("invalid_waitlist_note"));
    }
    Ok(Some(trimmed))
}
