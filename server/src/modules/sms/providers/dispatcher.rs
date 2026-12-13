use std::sync::Arc;

use sqlx::PgPool;
use tokio::task::JoinSet;

use super::{
    super::{repository, results},
    SmsMessage, SmsProvider,
};

/// Claims and dispatches due SMS jobs in parallel up to `max_concurrency` until the queue drains.
///
/// # Errors
/// Returns an error if claiming due jobs from PostgreSQL fails.
pub async fn dispatch_due_jobs<P: SmsProvider + 'static>(
    pool: &PgPool,
    provider: &Arc<P>,
    max_concurrency: u32,
) -> Result<usize, sqlx::Error> {
    let mut dispatched = 0;

    loop {
        let jobs =
            repository::claim_jobs_for_provider(pool, provider.id(), max_concurrency).await?;
        if jobs.is_empty() {
            return Ok(dispatched);
        }

        let mut in_flight = JoinSet::new();
        for job in jobs {
            let pool = pool.clone();
            let provider = Arc::clone(provider);
            in_flight.spawn(async move {
                let delivery = provider
                    .send(SmsMessage {
                        to: &job.recipient_phone,
                        text: &job.message_text,
                    })
                    .await;
                if let Err(error) =
                    results::record_result(&pool, job.id, job.attempt, delivery.as_attempt_result())
                        .await
                {
                    eprintln!(
                        "SMS dispatcher could not save result for {}: {error}",
                        job.id
                    );
                }
            });
        }

        while let Some(joined) = in_flight.join_next().await {
            match joined {
                Ok(()) => dispatched += 1,
                Err(error) => eprintln!("SMS dispatch task panicked: {error}"),
            }
        }
    }
}
