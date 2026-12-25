mod config;
mod db;
mod modules;
mod request_origin;
mod router;
mod state;

use std::{error::Error, sync::Arc};

use tokio::net::TcpListener;

use crate::modules::profile::AvatarStorage;

/// Shared SMS delivery primitives used by the `sms_scheduler` binary.
pub mod sms_delivery {
    pub use crate::config::{DeliveryBackend, load_delivery_backend};
    pub use crate::modules::sms::{
        providers::{SmsProvider, dispatcher::dispatch_due_jobs},
        recover_stuck_attempts,
    };
}

/// Starts the Payra HTTP server using environment configuration.
///
/// # Errors
/// Returns an error if configuration, database setup, or TCP binding fails.
pub async fn serve() -> Result<(), Box<dyn Error>> {
    let settings = config::load()?;
    let pool = db::create_pool(&settings.database_url)?;
    let ui_origin = settings.ui_origin.parse::<axum::http::HeaderValue>()?;
    let google = modules::auth::GoogleVerifier::new(
        &settings.google_client_id,
        &settings.google_client_secret,
        &settings.ui_origin,
    )?;
    let token_signer =
        modules::auth::TokenSigner::new(&settings.access_jwt_secret, &settings.refresh_jwt_secret);
    let api_origin = reqwest::Url::parse(&settings.api_origin)?;
    let avatar_storage = settings
        .avatar_storage
        .map(AvatarStorage::new)
        .transpose()?
        .map(Arc::new);

    let listener = TcpListener::bind(settings.bind_addr.as_str()).await?;
    let mcp = modules::mcp::routes(pool.clone());
    let android_gateway = settings.android_gateway_key_sha256.map(|key_sha256| {
        modules::sms::providers::android::routes(pool.clone(), settings.database_url, key_sha256)
    });
    let state = state::AppState {
        pool,
        google,
        ui_origin,
        token_signer,
        api_origin,
        media_base_url: settings.media_base_url,
        avatar_storage,
        starter_credits: settings.starter_credits,
    };
    let mut app = router::build(state).merge(mcp);
    if let Some(gateway) = android_gateway {
        app = app.merge(gateway);
    }

    axum::serve(listener, app).await?;
    Ok(())
}
