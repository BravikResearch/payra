use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    SmsCaller,
    phone::normalize_phone,
    repository::{self, SavedRecipient},
};
use crate::modules::auth::{AccessIdentity, AccountLock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SaveRecipientRequest {
    phone: String,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateRecipientRequest {
    #[serde(default, deserialize_with = "deserialize_present_field")]
    phone: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_field")]
    name: Option<Option<String>>,
}

// A missing field uses the default. A present name can explicitly contain null.
fn deserialize_present_field<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Serialize)]
pub(crate) struct SavedRecipientOutcome {
    pub(crate) created: bool,
    pub(crate) contact: SavedRecipient,
}

pub(crate) enum RecipientRejection {
    InvalidId,
    InvalidPhone,
    InvalidName,
    EmptyUpdate,
    NotFound,
    PhoneAlreadySaved,
    LimitReached,
    InactiveSession,
    Unavailable,
}

impl RecipientRejection {
    pub(crate) fn error_code(&self) -> &'static str {
        match self {
            Self::InvalidId => "invalid_recipient_id",
            Self::InvalidPhone => "invalid_recipient",
            Self::InvalidName => "invalid_recipient_name",
            Self::EmptyUpdate => "empty_recipient_update",
            Self::NotFound => "recipient_not_found",
            Self::PhoneAlreadySaved => "recipient_phone_already_saved",
            Self::LimitReached => "sms_recipient_limit_reached",
            Self::InactiveSession => "sms_session_inactive",
            Self::Unavailable => "sms_recipients_unavailable",
        }
    }
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

impl From<sqlx::Error> for RecipientRejection {
    fn from(error: sqlx::Error) -> Self {
        if error
            .as_database_error()
            .and_then(|error| error.constraint())
            == Some("sms_recipients_account_phone_key")
        {
            Self::PhoneAlreadySaved
        } else {
            Self::Unavailable
        }
    }
}

impl IntoResponse for RecipientRejection {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidId => StatusCode::BAD_REQUEST,
            Self::InvalidPhone | Self::InvalidName | Self::EmptyUpdate => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::PhoneAlreadySaved | Self::LimitReached => StatusCode::CONFLICT,
            Self::InactiveSession => StatusCode::UNAUTHORIZED,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        };
        (
            status,
            Json(ErrorResponse {
                error: self.error_code(),
            }),
        )
            .into_response()
    }
}

/// Lists all saved contacts belonging to `account_id`.
pub(crate) async fn list_for_account(
    pool: &PgPool,
    account_id: Uuid,
) -> Result<Vec<SavedRecipient>, sqlx::Error> {
    repository::list_recipients(pool, account_id).await
}

/// Saves a contact for `caller`, or returns the existing row if that phone is already saved.
pub(crate) async fn save_for_caller(
    pool: &PgPool,
    caller: SmsCaller,
    phone: &str,
    name: Option<&str>,
) -> Result<SavedRecipientOutcome, RecipientRejection> {
    let phone = normalize_phone(phone).ok_or(RecipientRejection::InvalidPhone)?;
    let name = normalize_name(name)?;

    let mut tx = begin_recipient_write(pool, caller).await?;
    let account_id = caller.account_id();
    let outcome = match repository::insert_recipient(&mut tx, account_id, &phone, name).await? {
        Some(contact) => SavedRecipientOutcome {
            created: true,
            contact,
        },
        None => SavedRecipientOutcome {
            created: false,
            contact: repository::find_recipient(&mut tx, account_id, &phone)
                .await?
                .ok_or(RecipientRejection::LimitReached)?,
        },
    };
    tx.commit().await?;

    Ok(outcome)
}

pub(super) async fn list(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
) -> Result<Json<Vec<SavedRecipient>>, RecipientRejection> {
    let recipients = list_for_account(&pool, identity.account_id()).await?;
    Ok(Json(recipients))
}

pub(super) async fn save(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Json(request): Json<SaveRecipientRequest>,
) -> Result<(StatusCode, Json<SavedRecipient>), RecipientRejection> {
    let outcome = save_for_caller(
        &pool,
        SmsCaller::Session(identity),
        &request.phone,
        request.name.as_deref(),
    )
    .await?;
    let status = if outcome.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(outcome.contact)))
}

pub(super) async fn update(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Path(recipient_id): Path<String>,
    Json(request): Json<UpdateRecipientRequest>,
) -> Result<Json<SavedRecipient>, RecipientRejection> {
    let recipient_id = Uuid::parse_str(&recipient_id).map_err(|_| RecipientRejection::InvalidId)?;
    if request.phone.is_none() && request.name.is_none() {
        return Err(RecipientRejection::EmptyUpdate);
    }
    let phone = request
        .phone
        .as_deref()
        .map(|phone| normalize_phone(phone).ok_or(RecipientRejection::InvalidPhone))
        .transpose()?;
    let name = request
        .name
        .as_ref()
        .map(|name| normalize_name(name.as_deref()))
        .transpose()?;

    let mut tx = begin_recipient_write(&pool, SmsCaller::Session(identity)).await?;

    let recipient = repository::update_recipient(
        &mut tx,
        identity.account_id(),
        recipient_id,
        phone.as_deref(),
        name,
    )
    .await?
    .ok_or(RecipientRejection::NotFound)?;
    tx.commit().await?;

    Ok(Json(recipient))
}

pub(super) async fn delete(
    State(pool): State<PgPool>,
    Extension(identity): Extension<AccessIdentity>,
    Path(recipient_id): Path<String>,
) -> Result<StatusCode, RecipientRejection> {
    let recipient_id = Uuid::parse_str(&recipient_id).map_err(|_| RecipientRejection::InvalidId)?;
    let mut tx = begin_recipient_write(&pool, SmsCaller::Session(identity)).await?;
    if !repository::delete_recipient(&mut tx, identity.account_id(), recipient_id).await? {
        return Err(RecipientRejection::NotFound);
    }
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn begin_recipient_write(
    pool: &PgPool,
    caller: SmsCaller,
) -> Result<Transaction<'_, Postgres>, RecipientRejection> {
    let mut tx = pool.begin().await?;
    // Serialize contact writes for this account before checking the limit or resolving a duplicate.
    if !caller
        .lock_for_write(&mut tx, AccountLock::NoKeyUpdate)
        .await?
    {
        return Err(RecipientRejection::InactiveSession);
    }
    Ok(tx)
}

fn normalize_name(name: Option<&str>) -> Result<Option<&str>, RecipientRejection> {
    let name = name.map(str::trim).filter(|name| !name.is_empty());
    if name.is_some_and(|name| name.contains('\0')) {
        return Err(RecipientRejection::InvalidName);
    }
    Ok(name)
}
