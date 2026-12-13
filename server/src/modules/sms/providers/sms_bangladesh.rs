use std::{borrow::Cow, time::Duration};

use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;

use super::{DeliveryOutcome, SmsMessage, SmsProvider};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

pub struct SmsBangladeshConfig {
    pub api_url: Url,
    pub user: String,
    pub password: String,
    pub from: String,
}

pub struct SmsBangladeshProvider {
    client: Client,
    config: SmsBangladeshConfig,
}

impl SmsBangladeshProvider {
    /// Builds an SMS Bangladesh HTTP provider with strict connect and request timeouts.
    ///
    /// # Errors
    /// Returns an error if the underlying `reqwest::Client` cannot be initialized.
    pub fn new(config: SmsBangladeshConfig) -> Result<Self, reqwest::Error> {
        let client = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()?;
        Ok(Self { client, config })
    }
}

impl SmsProvider for SmsBangladeshProvider {
    fn id(&self) -> &'static str {
        "sms_bangladesh"
    }

    async fn send(&self, message: SmsMessage<'_>) -> DeliveryOutcome {
        let to = message.to.strip_prefix('+').unwrap_or(message.to);
        let mut url = self.config.api_url.clone();
        url.query_pairs_mut().extend_pairs([
            ("user", self.config.user.as_str()),
            ("password", self.config.password.as_str()),
            ("from", self.config.from.as_str()),
            ("to", to),
            ("text", message.text),
        ]);

        let response = match self.client.get(url).send().await {
            Ok(response) => response,
            Err(error) if error.is_connect() => {
                return DeliveryOutcome::Failed {
                    reason: Cow::Borrowed("connect_failed"),
                };
            }
            Err(error) if error.is_timeout() => {
                return DeliveryOutcome::Unknown {
                    reason: Cow::Borrowed("request_timed_out"),
                };
            }
            Err(_) => {
                return DeliveryOutcome::Unknown {
                    reason: Cow::Borrowed("transport_error"),
                };
            }
        };

        let status = response.status();
        if !status.is_success() {
            return classify_http_status(status);
        }

        let Ok(body) = response.json::<ApiResponse>().await else {
            return DeliveryOutcome::Unknown {
                reason: Cow::Borrowed("invalid_response"),
            };
        };

        classify_api_response(&body)
    }
}

#[derive(Deserialize)]
struct ApiResponse {
    response_code: Option<i32>,
    success: Option<i32>,
    #[serde(default)]
    delivery_status: Vec<DeliveryStatusItem>,
}

#[derive(Deserialize)]
struct DeliveryStatusItem {
    #[serde(rename = "Status")]
    status: Option<i32>,
}

fn classify_http_status(status: StatusCode) -> DeliveryOutcome {
    let reason = Cow::Owned(format!("http_{}", status.as_u16()));
    match status {
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
            DeliveryOutcome::Rejected { reason }
        }
        _ => DeliveryOutcome::Failed { reason },
    }
}

fn classify_api_response(body: &ApiResponse) -> DeliveryOutcome {
    let item_failed = body
        .delivery_status
        .first()
        .is_some_and(|item| item.status == Some(0));

    match body.response_code {
        Some(100) if !item_failed => DeliveryOutcome::Sent { provider_ref: None },
        Some(100) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("recipient_rejected"),
        },
        Some(103) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("invalid_recipient"),
        },
        Some(104) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("invalid_message"),
        },
        Some(105) => DeliveryOutcome::Failed {
            reason: Cow::Borrowed("auth_failed"),
        },
        Some(106) => DeliveryOutcome::Failed {
            reason: Cow::Borrowed("insufficient_provider_balance"),
        },
        Some(108) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("message_too_long"),
        },
        Some(code) => DeliveryOutcome::Failed {
            reason: Cow::Owned(format!("provider_code_{code}")),
        },
        None if body.success == Some(1) && !item_failed => {
            DeliveryOutcome::Sent { provider_ref: None }
        }
        None => DeliveryOutcome::Unknown {
            reason: Cow::Borrowed("missing_response_code"),
        },
    }
}
