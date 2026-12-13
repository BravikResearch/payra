pub(crate) mod android;
pub(crate) mod dispatcher;
pub(crate) mod sms_bangladesh;

use std::{borrow::Cow, future::Future};

use super::results::{AttemptResult, Outcome};

/// Normalized SMS payload passed to any HTTP SMS provider.
pub struct SmsMessage<'a> {
    pub to: &'a str,
    pub text: &'a str,
}

/// Provider-agnostic outcome returned by an HTTP SMS provider.
pub enum DeliveryOutcome {
    Sent { provider_ref: Option<String> },
    Failed { reason: Cow<'static, str> },
    Rejected { reason: Cow<'static, str> },
    Unknown { reason: Cow<'static, str> },
}

impl DeliveryOutcome {
    fn as_attempt_result(&self) -> AttemptResult<'_> {
        match self {
            Self::Sent { provider_ref } => AttemptResult {
                outcome: Outcome::Sent,
                provider_ref: provider_ref.as_deref(),
                provider_error: None,
            },
            Self::Failed { reason } => AttemptResult {
                outcome: Outcome::Failed,
                provider_ref: None,
                provider_error: Some(reason.as_ref()),
            },
            Self::Rejected { reason } => AttemptResult {
                outcome: Outcome::Rejected,
                provider_ref: None,
                provider_error: Some(reason.as_ref()),
            },
            Self::Unknown { reason } => AttemptResult {
                outcome: Outcome::Unknown,
                provider_ref: None,
                provider_error: Some(reason.as_ref()),
            },
        }
    }
}

/// Interface implemented by outbound HTTP SMS providers.
pub trait SmsProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn send(&self, message: SmsMessage<'_>) -> impl Future<Output = DeliveryOutcome> + Send;
}
