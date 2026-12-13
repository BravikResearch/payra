mod catalog;
mod protocol;
mod tools;

use axum::{Router, extract::DefaultBodyLimit, middleware, routing::post};
use sqlx::PgPool;

use crate::modules::tokens;

const MAX_MCP_REQUEST_BYTES: usize = 64 * 1024;

/// Builds the stateless remote MCP endpoint (`POST /mcp`), guarded by personal access tokens.
pub(crate) fn routes(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/mcp",
            post(protocol::handle_request).layer(DefaultBodyLimit::max(MAX_MCP_REQUEST_BYTES)),
        )
        .layer(middleware::from_fn_with_state(
            pool.clone(),
            tokens::require_api_token,
        ))
        .with_state(pool)
}
