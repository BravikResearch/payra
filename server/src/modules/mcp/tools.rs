use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use sqlx::PgPool;

use crate::modules::{
    sms::{
        self, JobListRequest, JobWriteRejection, Period, RecipientRejection, ScheduleRejection,
        ScheduleRequest, SmsCaller, UpdateJobRequest,
    },
    tokens::TokenIdentity,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ToolCallResult {
    content: [ToolContent; 1],
    is_error: bool,
}

#[derive(Serialize)]
struct ToolContent {
    #[serde(rename = "type")]
    kind: &'static str,
    text: String,
}

#[derive(Serialize)]
struct ToolErrorPayload<'a> {
    error: &'a str,
    message: &'a str,
}

#[derive(Serialize)]
struct ContactsPayload<T> {
    contacts: T,
}

#[derive(Serialize)]
struct JobUpdatedPayload<'a> {
    updated: bool,
    job_id: &'a str,
}

#[derive(Serialize)]
struct JobDeletedPayload<'a> {
    deleted: bool,
    job_id: &'a str,
}

impl ToolCallResult {
    fn ok(payload: &impl Serialize) -> Self {
        let text = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_owned());
        Self {
            content: [ToolContent { kind: "text", text }],
            is_error: false,
        }
    }

    fn error(code: &str, message: &str) -> Self {
        let payload = ToolErrorPayload {
            error: code,
            message,
        };
        let text = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
        Self {
            content: [ToolContent { kind: "text", text }],
            is_error: true,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnalyticsArgs {
    #[serde(default)]
    period: Period,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveContactArgs {
    phone: String,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditSmsArgs {
    job_id: String,
    message: Option<String>,
    send_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteSmsArgs {
    job_id: String,
}

/// Routes a `tools/call` request to the matching Payra SMS service function.
pub(super) async fn execute(
    pool: &PgPool,
    identity: TokenIdentity,
    name: &str,
    arguments: Value,
) -> Result<ToolCallResult, &'static str> {
    let result = match name {
        "get_credit_balance" => get_credit_balance(pool, identity, arguments).await,
        "get_analytics" => get_analytics(pool, identity, arguments).await,
        "list_contacts" => list_contacts(pool, identity, arguments).await,
        "save_contact" => save_contact(pool, identity, arguments).await,
        "list_messages" => list_messages(pool, identity, arguments).await,
        "schedule_sms" => schedule_sms(pool, identity, arguments).await,
        "edit_sms" => edit_sms(pool, identity, arguments).await,
        "delete_sms" => delete_sms(pool, identity, arguments).await,
        _ => return Err("Unknown tool"),
    };
    Ok(result)
}

async fn get_credit_balance(
    pool: &PgPool,
    identity: TokenIdentity,
    arguments: Value,
) -> ToolCallResult {
    if let Err(err) = parse_args::<EmptyArgs>(arguments) {
        return err;
    }
    match sms::get_balance(pool, identity.account_id).await {
        Ok(balance) => ToolCallResult::ok(&balance),
        Err(error) => {
            eprintln!("MCP get_credit_balance failed: {error}");
            ToolCallResult::error(
                "sms_credit_balance_unavailable",
                "Failed to load SMS credit balance.",
            )
        }
    }
}

async fn get_analytics(pool: &PgPool, identity: TokenIdentity, arguments: Value) -> ToolCallResult {
    let args = match parse_args::<AnalyticsArgs>(arguments) {
        Ok(args) => args,
        Err(err) => return err,
    };
    match sms::get_summary(pool, identity.account_id, args.period).await {
        Ok(summary) => ToolCallResult::ok(&summary),
        Err(error) => {
            eprintln!("MCP get_analytics failed: {error}");
            ToolCallResult::error("sms_analytics_unavailable", "Failed to load SMS analytics.")
        }
    }
}

async fn list_contacts(pool: &PgPool, identity: TokenIdentity, arguments: Value) -> ToolCallResult {
    if let Err(err) = parse_args::<EmptyArgs>(arguments) {
        return err;
    }
    match sms::list_contacts(pool, identity.account_id).await {
        Ok(contacts) => ToolCallResult::ok(&ContactsPayload { contacts }),
        Err(error) => {
            eprintln!("MCP list_contacts failed: {error}");
            ToolCallResult::error(
                "sms_recipients_unavailable",
                "Failed to load saved contacts.",
            )
        }
    }
}

async fn save_contact(pool: &PgPool, identity: TokenIdentity, arguments: Value) -> ToolCallResult {
    let args = match parse_args::<SaveContactArgs>(arguments) {
        Ok(args) => args,
        Err(err) => return err,
    };
    match sms::save_contact(
        pool,
        SmsCaller::ApiToken(identity),
        &args.phone,
        args.name.as_deref(),
    )
    .await
    {
        Ok(outcome) => ToolCallResult::ok(&outcome),
        Err(RecipientRejection::InactiveSession) => inactive_token_error(),
        Err(rejection) => ToolCallResult::error(
            rejection.error_code(),
            "Could not save contact with the provided details.",
        ),
    }
}

async fn list_messages(pool: &PgPool, identity: TokenIdentity, arguments: Value) -> ToolCallResult {
    let args = match parse_args::<JobListRequest>(arguments) {
        Ok(args) => args,
        Err(err) => return err,
    };
    match sms::list_for_account(pool, identity.account_id, args).await {
        Ok(response) => ToolCallResult::ok(&response),
        Err(rejection) => ToolCallResult::error(
            rejection.error_code(),
            "Could not list messages with the provided filters.",
        ),
    }
}

async fn schedule_sms(pool: &PgPool, identity: TokenIdentity, arguments: Value) -> ToolCallResult {
    let args = match parse_args::<ScheduleRequest>(arguments) {
        Ok(args) => args,
        Err(err) => return err,
    };
    match sms::schedule_for_caller(pool, SmsCaller::ApiToken(identity), &args).await {
        Ok(response) => ToolCallResult::ok(&response),
        Err(ScheduleRejection::InactiveSession) => inactive_token_error(),
        Err(rejection) => {
            ToolCallResult::error(rejection.error_code(), "Could not schedule SMS jobs.")
        }
    }
}

async fn edit_sms(pool: &PgPool, identity: TokenIdentity, arguments: Value) -> ToolCallResult {
    let args = match parse_args::<EditSmsArgs>(arguments) {
        Ok(args) => args,
        Err(err) => return err,
    };
    let request = UpdateJobRequest {
        message: args.message,
        send_at: args.send_at,
    };
    match sms::update_for_caller(pool, SmsCaller::ApiToken(identity), &args.job_id, request).await {
        Ok(()) => ToolCallResult::ok(&JobUpdatedPayload {
            updated: true,
            job_id: &args.job_id,
        }),
        Err(JobWriteRejection::InactiveSession) => inactive_token_error(),
        Err(rejection) => ToolCallResult::error(rejection.error_code(), "Could not edit SMS job."),
    }
}

async fn delete_sms(pool: &PgPool, identity: TokenIdentity, arguments: Value) -> ToolCallResult {
    let args = match parse_args::<DeleteSmsArgs>(arguments) {
        Ok(args) => args,
        Err(err) => return err,
    };
    match sms::delete_for_caller(pool, SmsCaller::ApiToken(identity), &args.job_id).await {
        Ok(()) => ToolCallResult::ok(&JobDeletedPayload {
            deleted: true,
            job_id: &args.job_id,
        }),
        Err(JobWriteRejection::InactiveSession) => inactive_token_error(),
        Err(rejection) => {
            ToolCallResult::error(rejection.error_code(), "Could not delete SMS job.")
        }
    }
}

fn parse_args<T: DeserializeOwned>(arguments: Value) -> Result<T, ToolCallResult> {
    let normalized = if arguments.is_null() {
        Value::Object(Map::new())
    } else {
        arguments
    };
    serde_json::from_value(normalized)
        .map_err(|error| ToolCallResult::error("invalid_arguments", &error.to_string()))
}

fn inactive_token_error() -> ToolCallResult {
    ToolCallResult::error(
        "api_token_inactive",
        "This API token has been revoked or its account is inactive.",
    )
}
