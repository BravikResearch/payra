mod middleware;
mod repository;
mod routes;

pub(super) const TOKEN_PREFIX: &str = "payra_";
pub(super) const TOKEN_SECRET_HEX_LEN: usize = 64;
pub(super) const TOKEN_DISPLAY_PREFIX_LEN: usize = 12;
pub(super) const MAX_ACTIVE_TOKENS: i64 = 10;

pub(crate) use self::{
    middleware::{TokenIdentity, require_api_token},
    repository::lock_active_token,
    routes::routes,
};
