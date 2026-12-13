use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    MAX_ACTIVE_TOKENS, TOKEN_DISPLAY_PREFIX_LEN, TOKEN_PREFIX,
    repository::{self, ApiToken},
};
use crate::{
    modules::auth::{self, AccessIdentity, AccountLock},
    state::AppState,
};

const MAX_REQUEST_BYTES: usize = 4 * 1024;
const MAX_TOKEN_NAME_CHARS: usize = 60;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateTokenRequest {
    name: String,
}

#[derive(Serialize)]
struct ListTokensResponse {
    tokens: Vec<ApiToken>,
    max_tokens: i64,
}

#[derive(Serialize)]
struct CreateTokenResponse {
    token: String,
    api_token: ApiToken,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

enum TokenRejection {
    BadRequest(&'static str),
    Invalid(&'static str),
    InactiveSession,
    NotFound,
    LimitReached,
    Unavailable,
}

impl From<sqlx::Error> for TokenRejection {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl IntoResponse for TokenRejection {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::BadRequest(error) => (StatusCode::BAD_REQUEST, error),
            Self::Invalid(error) => (StatusCode::UNPROCESSABLE_ENTITY, error),
            Self::InactiveSession => (StatusCode::UNAUTHORIZED, "api_token_session_inactive"),
            Self::NotFound => (StatusCode::NOT_FOUND, "api_token_not_found"),
            Self::LimitReached => (StatusCode::CONFLICT, "api_token_limit_reached"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "api_tokens_unavailable"),
        };
        (status, Json(ErrorResponse { error })).into_response()
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/tokens",
            get(list)
                .post(create)
                .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES)),
        )
        .route("/api/tokens/{token_id}", delete(revoke))
}

async fn list(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
) -> Result<impl IntoResponse, TokenRejection> {
    let tokens = repository::list_active_tokens(&pool, identity.account_id()).await?;
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(ListTokensResponse {
            tokens,
            max_tokens: MAX_ACTIVE_TOKENS,
        }),
    ))
}

async fn create(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Json(request): Json<CreateTokenRequest>,
) -> Result<impl IntoResponse, TokenRejection> {
    let name = parse_token_name(&request.name)?;
    let (raw_token, token_hash) = generate_token().map_err(|_| TokenRejection::Unavailable)?;
    let token_prefix = &raw_token[..TOKEN_DISPLAY_PREFIX_LEN];

    let mut tx = pool.begin().await?;
    if !auth::lock_active_session(&mut tx, identity, AccountLock::NoKeyUpdate).await? {
        return Err(TokenRejection::InactiveSession);
    }

    let api_token = repository::insert_token(
        &mut tx,
        identity.account_id(),
        name,
        token_prefix,
        &token_hash,
    )
    .await?
    .ok_or(TokenRejection::LimitReached)?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        [(CACHE_CONTROL, "no-store")],
        Json(CreateTokenResponse {
            token: raw_token,
            api_token,
        }),
    ))
}

async fn revoke(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Path(token_id): Path<String>,
) -> Result<StatusCode, TokenRejection> {
    let token_id =
        Uuid::parse_str(&token_id).map_err(|_| TokenRejection::BadRequest("invalid_token_id"))?;

    let mut tx = pool.begin().await?;
    if !auth::lock_active_session(&mut tx, identity, AccountLock::KeyShare).await? {
        return Err(TokenRejection::InactiveSession);
    }

    if !repository::revoke_token(&mut tx, identity.account_id(), token_id).await? {
        return Err(TokenRejection::NotFound);
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn parse_token_name(input: &str) -> Result<&str, TokenRejection> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_TOKEN_NAME_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(TokenRejection::Invalid("invalid_token_name"));
    }
    Ok(trimmed)
}

fn generate_token() -> Result<(String, [u8; 32]), getrandom::Error> {
    let mut raw_bytes = [0u8; 32];
    getrandom::fill(&mut raw_bytes)?;
    let token = format!("{TOKEN_PREFIX}{}", hex::encode(raw_bytes));
    let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    Ok((token, hash))
}
