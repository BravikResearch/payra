mod scheduler;

use std::{env, error::Error};

use payra::sms_delivery::{DeliveryBackend, load_delivery_backend};
use sqlx::postgres::PgPoolOptions;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    match dotenvy::dotenv() {
        Ok(_) => {}
        Err(error) if error.not_found() => {}
        Err(_) => return Err("could not load .env".into()),
    }

    let database_url = env::var("DATABASE_URL")?;
    let backend = load_delivery_backend()?;
    let max_connections = match &backend {
        DeliveryBackend::Android => 3,
        // Reserve connections for the listener, expiry timer, recovery loop, and parallel sends.
        DeliveryBackend::SmsBangladesh {
            max_concurrency, ..
        } => max_concurrency.saturating_add(3).min(20),
    };

    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect_lazy(&database_url)?;
    scheduler::run(&pool, backend).await?;
    Ok(())
}
