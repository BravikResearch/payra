use std::time::Duration;

use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, Path, Request, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{
        HeaderMap, StatusCode,
        header::{AUTHORIZATION, CACHE_CONTROL},
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::PgListener};
use subtle::ConstantTimeEq;
use tokio::{sync::watch, time::sleep};
use uuid::Uuid;

use super::super::{
    repository::{self, ClaimedJob},
    results::{self, AttemptResult, Outcome, ResultRecord},
};

const ANDROID_PROVIDER_ID: &str = "android";
const WORK_CHANNEL: &str = "sms_work_available";
const WORK_NOTICE: &str = r#"{"type":"work_available"}"#;

#[derive(Clone)]
struct GatewayState {
    pool: PgPool,
    notices: watch::Receiver<()>,
}

#[derive(Serialize)]
struct GatewayJobResponse {
    id: String,
    attempt: i32,
    to: String,
    text: String,
}

impl From<ClaimedJob> for GatewayJobResponse {
    fn from(job: ClaimedJob) -> Self {
        Self {
            id: job.id.to_string(),
            attempt: job.attempt,
            to: job.recipient_phone,
            text: job.message_text,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum GatewayStatus {
    Sent,
    Failed,
    Partial,
    Unknown,
}

impl From<GatewayStatus> for Outcome {
    fn from(status: GatewayStatus) -> Self {
        match status {
            GatewayStatus::Sent => Self::Sent,
            GatewayStatus::Failed => Self::Failed,
            GatewayStatus::Partial => Self::Partial,
            GatewayStatus::Unknown => Self::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct ResultRequest {
    attempt: i32,
    status: GatewayStatus,
}

#[derive(Serialize)]
struct ResultAck {
    id: String,
    attempt: i32,
}

pub(crate) fn routes(pool: PgPool, database_url: String, key_sha256: [u8; 32]) -> Router {
    let (notify, notices) = watch::channel(());
    tokio::spawn(relay_work(database_url, pool.clone(), notify));

    Router::new()
        .route("/api/sms/gateway/ws", get(upgrade))
        .route("/api/sms/gateway/jobs/claim", post(claim))
        .route(
            "/api/sms/gateway/jobs/{job_id}/result",
            post(report_result).layer(DefaultBodyLimit::max(1024)),
        )
        .route_layer(middleware::from_fn_with_state(
            key_sha256,
            authorize_gateway,
        ))
        .with_state(GatewayState { pool, notices })
}

async fn upgrade(State(state): State<GatewayState>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |socket| serve_socket(socket, state))
}

async fn claim(State(state): State<GatewayState>) -> Result<Response, StatusCode> {
    let job = repository::claim_job_for_android(&state.pool, ANDROID_PROVIDER_ID)
        .await
        .map_err(|error| {
            eprintln!("SMS gateway could not confirm a claim: {error}");
            StatusCode::SERVICE_UNAVAILABLE
        })?;

    Ok(match job {
        Some(job) => (
            [(CACHE_CONTROL, "no-store")],
            Json(GatewayJobResponse::from(job)),
        )
            .into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

async fn report_result(
    State(state): State<GatewayState>,
    Path(job_id): Path<String>,
    Json(report): Json<ResultRequest>,
) -> Result<Json<ResultAck>, StatusCode> {
    let job_id = Uuid::parse_str(&job_id).map_err(|_| StatusCode::BAD_REQUEST)?;
    if report.attempt < 1 {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }

    let result = results::record_result(
        &state.pool,
        job_id,
        report.attempt,
        AttemptResult {
            outcome: report.status.into(),
            provider_ref: None,
            provider_error: None,
        },
    )
    .await
    .map_err(|error| {
        eprintln!("SMS gateway could not confirm a result: {error}");
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    match result {
        ResultRecord::Acknowledged => Ok(Json(ResultAck {
            id: job_id.to_string(),
            attempt: report.attempt,
        })),
        ResultRecord::NotFound => Err(StatusCode::NOT_FOUND),
        ResultRecord::Conflict => Err(StatusCode::CONFLICT),
    }
}

async fn authorize_gateway(
    State(key_sha256): State<[u8; 32]>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    require_gateway_key(request.headers(), &key_sha256)?;
    Ok(next.run(request).await)
}

fn require_gateway_key(headers: &HeaderMap, expected: &[u8; 32]) -> Result<(), StatusCode> {
    let mut values = headers.get_all(AUTHORIZATION).iter();
    let Some((scheme, key)) = values
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
    else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    if values.next().is_some()
        || !scheme.eq_ignore_ascii_case("bearer")
        || key.len() != 64
        || !key.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let supplied: [u8; 32] = Sha256::digest(key.as_bytes()).into();
    if bool::from(supplied.ct_eq(expected)) {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

async fn serve_socket(
    mut socket: WebSocket,
    GatewayState {
        pool, mut notices, ..
    }: GatewayState,
) {
    // Subscribe before checking work so changes during the query are still observed.
    notices.mark_unchanged();
    match repository::has_android_claimable_work(&pool, ANDROID_PROVIDER_ID).await {
        Ok(true) => {
            if socket
                .send(Message::Text(WORK_NOTICE.into()))
                .await
                .is_err()
            {
                return;
            }
        }
        Ok(false) => {}
        Err(error) => {
            eprintln!("SMS gateway could not check claimable work: {error}");
            return;
        }
    }

    loop {
        tokio::select! {
            message = socket.recv() => match message {
                None | Some(Ok(Message::Close(_)) | Err(_)) => return,
                Some(Ok(_)) => {}
            },
            change = notices.changed() => {
                if change.is_err() || socket.send(Message::Text(WORK_NOTICE.into())).await.is_err() {
                    return;
                }
            }
        }
    }
}

async fn relay_work(database_url: String, pool: PgPool, notify: watch::Sender<()>) {
    loop {
        if let Err(error) = listen_for_work(&database_url, &pool, &notify).await {
            eprintln!("SMS gateway listener failed: {error}. Retrying.");
        }
        sleep(Duration::from_secs(2)).await;
    }
}

async fn listen_for_work(
    database_url: &str,
    pool: &PgPool,
    notify: &watch::Sender<()>,
) -> Result<(), sqlx::Error> {
    let mut listener = PgListener::connect(database_url).await?;
    listener.listen(WORK_CHANNEL).await?;

    loop {
        // A None means SQLx has reconnected and restored LISTEN. Catch up from the table.
        if repository::has_android_claimable_work(pool, ANDROID_PROVIDER_ID).await? {
            notify.send_replace(());
        }
        while listener.try_recv().await?.is_some() {
            notify.send_replace(());
        }
    }
}
