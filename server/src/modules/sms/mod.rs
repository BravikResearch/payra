mod analytics;
mod credits;
mod encoding;
mod jobs;
mod phone;
pub(crate) mod providers;
mod recipients;
mod repository;
mod results;
mod routes;
mod scheduling;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::modules::{
    auth::{self, AccessIdentity, AccountLock},
    tokens::{self, TokenIdentity},
};

pub use self::results::recover_stuck_attempts;
pub(crate) use self::{
    analytics::{Period, get_summary},
    credits::get_balance,
    jobs::{
        JobListRequest, JobWriteRejection, UpdateJobRequest, delete_for_caller, list_for_account,
        update_for_caller,
    },
    recipients::{
        RecipientRejection, list_for_account as list_contacts, save_for_caller as save_contact,
    },
    routes::{ScheduleRejection, ScheduleRequest, routes, schedule_for_caller},
};

/// Authenticated principal for SMS writes (either a browser session or a personal access token).
#[derive(Clone, Copy)]
pub(crate) enum SmsCaller {
    Session(AccessIdentity),
    ApiToken(TokenIdentity),
}

impl SmsCaller {
    pub(super) fn account_id(self) -> Uuid {
        match self {
            Self::Session(identity) => identity.account_id(),
            Self::ApiToken(identity) => identity.account_id,
        }
    }

    pub(super) async fn lock_for_write(
        self,
        connection: &mut PgConnection,
        account_lock: AccountLock,
    ) -> Result<bool, sqlx::Error> {
        match self {
            Self::Session(identity) => {
                auth::lock_active_session(connection, identity, account_lock).await
            }
            Self::ApiToken(identity) => {
                tokens::lock_active_token(connection, identity, account_lock).await
            }
        }
    }
}
