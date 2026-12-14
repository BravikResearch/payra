use std::borrow::Cow;

use reqwest::Url;

use super::{DeliveryOutcome, SmsMessage, SmsProvider};

pub struct SmsBangladeshConfig {
    pub api_url: Url,
    pub user: String,
    pub password: String,
    pub from: String,
}

pub struct SmsBangladeshProvider {
    #[expect(
        dead_code,
        reason = "Used once SMS Bangladesh API docs are implemented after approval"
    )]
    config: SmsBangladeshConfig,
}

impl SmsBangladeshProvider {
    /// Builds the SMS Bangladesh provider placeholder until live API docs are confirmed.
    ///
    /// # Errors
    /// Kept fallible so adding `reqwest::Client` initialization later preserves the signature.
    pub fn new(config: SmsBangladeshConfig) -> Result<Self, reqwest::Error> {
        Ok(Self { config })
    }
}

impl SmsProvider for SmsBangladeshProvider {
    fn id(&self) -> &'static str {
        "sms_bangladesh"
    }

    async fn send(&self, _message: SmsMessage<'_>) -> DeliveryOutcome {
        // Implement the live HTTP request and response classification once SMS Bangladesh API
        // access and official documentation are approved.
        DeliveryOutcome::Failed {
            reason: Cow::Borrowed("sms_bangladesh_not_implemented"),
        }
    }
}
