use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    middleware::Next,
    response::Response,
};
use chrono::TimeDelta;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::{TOKEN_PREFIX, TOKEN_SECRET_HEX_LEN, repository};

const LAST_USED_REFRESH_INTERVAL: TimeDelta = TimeDelta::minutes(5);

#[derive(Clone, Copy)]
pub(crate) struct TokenIdentity {
    pub(crate) token_id: Uuid,
    pub(crate) account_id: Uuid,
}

/// Verifies `Authorization: Bearer payra_<64 hex>` against `api_tokens` and injects `TokenIdentity`.
pub(crate) async fn require_api_token(
    State(pool): State<PgPool>,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let raw_token = extract_bearer_token(request.headers())?;
    let token_hash: [u8; 32] = Sha256::digest(raw_token.as_bytes()).into();

    let found = repository::find_active_token_by_hash(&pool, &token_hash)
        .await
        .map_err(|error| {
            eprintln!("API token lookup failed: {error}");
            StatusCode::SERVICE_UNAVAILABLE
        })?
        .ok_or(StatusCode::UNAUTHORIZED)?;

    let should_touch = found
        .last_used_at
        .is_none_or(|used_at| found.checked_at - used_at >= LAST_USED_REFRESH_INTERVAL);
    if should_touch && let Err(error) = repository::touch_last_used(&pool, found.id).await {
        eprintln!("API token last_used_at update failed: {error}");
    }

    request.extensions_mut().insert(TokenIdentity {
        token_id: found.id,
        account_id: found.account_id,
    });
    Ok(next.run(request).await)
}

fn extract_bearer_token(headers: &HeaderMap) -> Result<&str, StatusCode> {
    let mut values = headers.get_all(AUTHORIZATION).iter();
    let Some((scheme, token)) = values
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
    else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    let Some(secret_hex) = token.strip_prefix(TOKEN_PREFIX) else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    if values.next().is_some()
        || !scheme.eq_ignore_ascii_case("bearer")
        || secret_hex.len() != TOKEN_SECRET_HEX_LEN
        || !secret_hex.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(token)
}
