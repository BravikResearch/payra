use std::{borrow::Cow, time::Duration};

use reqwest::{Client, Response, StatusCode, Url, redirect::Policy};
use serde::Deserialize;

use super::{DeliveryOutcome, SmsMessage, SmsProvider};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: usize = 16 * 1024;
const MAX_PROVIDER_REF_LEN: usize = 128;

pub struct SmsBangladeshConfig {
    pub api_url: Url,
    pub user: String,
    pub password: String,
    pub from: Option<String>,
}

pub struct SmsBangladeshProvider {
    client: Client,
    config: SmsBangladeshConfig,
}

#[derive(Deserialize)]
struct ApiResponse {
    success: Option<i64>,
    response_code: Option<i64>,
    delivery_status: Option<Vec<DeliveryStatusItem>>,
    status: Option<String>,
    smsid: Option<String>,
}

#[derive(Deserialize)]
struct DeliveryStatusItem {
    #[serde(rename = "Status")]
    status: Option<i64>,
    smsid: Option<String>,
}

impl SmsBangladeshProvider {
    /// Builds an HTTP client configured for SMS Bangladesh API delivery.
    ///
    /// # Errors
    /// Returns an error if the underlying `reqwest::Client` cannot be constructed.
    pub fn new(config: SmsBangladeshConfig) -> Result<Self, reqwest::Error> {
        let client = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            // Never follow redirects automatically so query-string credentials cannot leak.
            .redirect(Policy::none())
            .build()?;

        Ok(Self { client, config })
    }
}

impl SmsProvider for SmsBangladeshProvider {
    fn id(&self) -> &'static str {
        "sms_bangladesh"
    }

    async fn send(&self, message: SmsMessage<'_>) -> DeliveryOutcome {
        let url = build_request_url(&self.config, &message);
        let response = match self.client.get(url).send().await {
            Ok(response) => response,
            Err(error) => return classify_transport_error(error),
        };

        let status = response.status();
        if !status.is_success() {
            return classify_http_status(status);
        }

        let body = match read_bounded_body(response).await {
            Ok(body) => body,
            Err(reason) => return DeliveryOutcome::Unknown { reason },
        };

        match serde_json::from_slice::<ApiResponse>(&body) {
            Ok(parsed) => classify_response(parsed),
            Err(error) => {
                eprintln!("SMSBangladesh returned invalid JSON: {error}");
                DeliveryOutcome::Unknown {
                    reason: Cow::Borrowed("sms_bangladesh_invalid_json"),
                }
            }
        }
    }
}

fn build_request_url(config: &SmsBangladeshConfig, message: &SmsMessage<'_>) -> Url {
    let mut url = config.api_url.clone();
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("user", &config.user);
        pairs.append_pair("password", &config.password);
        if let Some(from) = config.from.as_deref() {
            pairs.append_pair("from", from);
        }
        pairs.append_pair("to", format_msisdn(message.to));
        pairs.append_pair("text", message.text);
    }
    url
}

fn format_msisdn(phone: &str) -> &str {
    phone.strip_prefix('+').unwrap_or(phone)
}

fn classify_transport_error(error: reqwest::Error) -> DeliveryOutcome {
    let is_connect = error.is_connect();
    let is_timeout = error.is_timeout();
    // Strip the URL before logging so query-string credentials are never written to logs.
    eprintln!("SMSBangladesh request failed: {}", error.without_url());

    if is_connect {
        DeliveryOutcome::Failed {
            reason: Cow::Borrowed("sms_bangladesh_connect_error"),
        }
    } else if is_timeout {
        DeliveryOutcome::Unknown {
            reason: Cow::Borrowed("sms_bangladesh_timeout"),
        }
    } else {
        DeliveryOutcome::Unknown {
            reason: Cow::Borrowed("sms_bangladesh_transport_error"),
        }
    }
}

fn classify_http_status(status: StatusCode) -> DeliveryOutcome {
    let reason = Cow::Owned(format!("sms_bangladesh_http_{}", status.as_u16()));
    if matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT
    ) || !status.is_client_error()
    {
        DeliveryOutcome::Failed { reason }
    } else {
        DeliveryOutcome::Rejected { reason }
    }
}

async fn read_bounded_body(mut response: Response) -> Result<Vec<u8>, Cow<'static, str>> {
    let initial_cap = response
        .content_length()
        .and_then(|len| usize::try_from(len).ok())
        .map_or(512, |len| len.min(MAX_RESPONSE_BYTES));
    let mut body = Vec::with_capacity(initial_cap);

    while let Some(chunk) = response.chunk().await.map_err(|error| {
        eprintln!(
            "SMSBangladesh response body read failed: {}",
            error.without_url()
        );
        Cow::Borrowed("sms_bangladesh_body_read_error")
    })? {
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            eprintln!("SMSBangladesh response exceeded {MAX_RESPONSE_BYTES} bytes");
            return Err(Cow::Borrowed("sms_bangladesh_response_too_large"));
        }
        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

fn classify_response(parsed: ApiResponse) -> DeliveryOutcome {
    if parsed.success != Some(1) {
        return classify_error_code(parsed.response_code);
    }

    if let Some(code) = parsed.response_code
        && code != 100
    {
        return classify_error_code(Some(code));
    }

    if let Some(item) = parsed.delivery_status.into_iter().flatten().next() {
        if item.status == Some(1) {
            return DeliveryOutcome::Sent {
                provider_ref: normalize_ref(item.smsid.or(parsed.smsid)),
            };
        }
        return DeliveryOutcome::Failed {
            reason: Cow::Borrowed("sms_bangladesh_recipient_failed"),
        };
    }

    if parsed
        .status
        .as_deref()
        .is_some_and(|status| status.eq_ignore_ascii_case("failed"))
    {
        return DeliveryOutcome::Failed {
            reason: Cow::Borrowed("sms_bangladesh_recipient_failed"),
        };
    }

    DeliveryOutcome::Sent {
        provider_ref: normalize_ref(parsed.smsid),
    }
}

fn classify_error_code(code: Option<i64>) -> DeliveryOutcome {
    match code {
        Some(101) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("sms_bangladesh_empty_user"),
        },
        Some(102) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("sms_bangladesh_empty_password"),
        },
        Some(103) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("sms_bangladesh_empty_recipient"),
        },
        Some(104) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("sms_bangladesh_empty_text"),
        },
        Some(105) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("sms_bangladesh_invalid_credentials"),
        },
        Some(108) => DeliveryOutcome::Rejected {
            reason: Cow::Borrowed("sms_bangladesh_message_too_long"),
        },
        Some(106) => DeliveryOutcome::Failed {
            reason: Cow::Borrowed("sms_bangladesh_insufficient_balance"),
        },
        Some(107) => DeliveryOutcome::Failed {
            reason: Cow::Borrowed("sms_bangladesh_reseller_insufficient_balance"),
        },
        Some(other) => DeliveryOutcome::Failed {
            reason: Cow::Owned(format!("sms_bangladesh_code_{other}")),
        },
        None => DeliveryOutcome::Failed {
            reason: Cow::Borrowed("sms_bangladesh_unsuccessful"),
        },
    }
}

fn normalize_ref(provider_ref: Option<String>) -> Option<String> {
    let raw = provider_ref?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let end = trimmed
        .char_indices()
        .nth(MAX_PROVIDER_REF_LEN)
        .map_or(trimmed.len(), |(idx, _)| idx);
    Some(trimmed[..end].to_owned())
}
