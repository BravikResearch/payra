use std::{env, error::Error, io, sync::Arc};

use reqwest::Url;

use crate::modules::sms::providers::sms_bangladesh::{SmsBangladeshConfig, SmsBangladeshProvider};

const DEFAULT_SMS_MAX_CONCURRENCY: u32 = 5;
const DEFAULT_STARTER_CREDITS: i32 = 10;
const DEFAULT_STARTER_CREDIT_VALIDITY_DAYS: i32 = 90;
const MAX_STARTER_CREDITS: i32 = 10_000;
const MAX_STARTER_CREDIT_VALIDITY_DAYS: i32 = 3650;

#[derive(Clone, Copy)]
pub(crate) struct StarterCreditsConfig {
    pub(crate) credits: i32,
    pub(crate) validity_days: i32,
}

enum SmsProviderKind {
    Android,
    SmsBangladesh,
}

/// Ready-to-run SMS delivery backend selected by `SMS_PROVIDER`.
pub enum DeliveryBackend {
    Android,
    SmsBangladesh {
        provider: Arc<SmsBangladeshProvider>,
        max_concurrency: u32,
    },
}

pub(crate) struct Config {
    pub(crate) database_url: String,
    pub(crate) bind_addr: String,
    pub(crate) ui_origin: String,
    pub(crate) api_origin: String,
    pub(crate) media_base_url: Url,
    pub(crate) avatar_storage: Option<AvatarStorageConfig>,
    pub(crate) google_client_id: String,
    pub(crate) google_client_secret: String,
    pub(crate) access_jwt_secret: String,
    pub(crate) refresh_jwt_secret: String,
    pub(crate) starter_credits: StarterCreditsConfig,
    pub(crate) android_gateway_key_sha256: Option<[u8; 32]>,
}

pub(crate) struct AvatarStorageConfig {
    pub(crate) endpoint: Url,
    pub(crate) public_base: Url,
    pub(crate) bucket: String,
    pub(crate) region: String,
    pub(crate) access_key: String,
    pub(crate) secret_key: String,
}

pub(crate) fn load() -> Result<Config, Box<dyn Error>> {
    let android_gateway_key_sha256 = match load_sms_provider_kind()? {
        SmsProviderKind::Android => Some(load_gateway_key_sha256()?),
        SmsProviderKind::SmsBangladesh => None,
    };

    let settings = Config {
        database_url: env::var("DATABASE_URL")?,
        bind_addr: env::var("BIND_ADDR")?,
        ui_origin: env::var("UI_ORIGIN")?,
        api_origin: env::var("API_ORIGIN")?,
        media_base_url: parse_http_url(&env::var("MEDIA_BASE_URL")?, "MEDIA_BASE_URL")?,
        avatar_storage: load_avatar_storage()?,
        google_client_id: env::var("GOOGLE_CLIENT_ID")?,
        google_client_secret: env::var("GOOGLE_CLIENT_SECRET")?,
        access_jwt_secret: env::var("ACCESS_JWT_SECRET")?,
        refresh_jwt_secret: env::var("REFRESH_JWT_SECRET")?,
        starter_credits: load_starter_credits()?,
        android_gateway_key_sha256,
    };
    if let Some(storage) = &settings.avatar_storage
        && storage.public_base.as_str().trim_end_matches('/')
            == settings.media_base_url.as_str().trim_end_matches('/')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "AVATAR_PUBLIC_BASE_URL must be separate from MEDIA_BASE_URL",
        )
        .into());
    }
    Ok(settings)
}

/// Loads and builds only the active SMS delivery backend required by `sms_scheduler`.
///
/// # Errors
/// Returns an error if `SMS_PROVIDER`, the active provider's settings, or HTTP client setup fails.
pub fn load_delivery_backend() -> Result<DeliveryBackend, Box<dyn Error>> {
    match load_sms_provider_kind()? {
        SmsProviderKind::Android => Ok(DeliveryBackend::Android),
        SmsProviderKind::SmsBangladesh => {
            let config = SmsBangladeshConfig {
                api_url: parse_https_or_loopback_url(
                    &required_setting("SMS_BANGLADESH_URL")?,
                    "SMS_BANGLADESH_URL",
                )?,
                user: required_setting("SMS_BANGLADESH_USER")?,
                password: required_setting("SMS_BANGLADESH_PASSWORD")?,
                from: optional_setting("SMS_BANGLADESH_FROM"),
            };
            let max_concurrency = load_sms_max_concurrency()?;
            let provider = Arc::new(SmsBangladeshProvider::new(config)?);
            Ok(DeliveryBackend::SmsBangladesh {
                provider,
                max_concurrency,
            })
        }
    }
}

fn load_starter_credits() -> Result<StarterCreditsConfig, io::Error> {
    let credits = load_bounded_i32(
        "STARTER_CREDITS",
        DEFAULT_STARTER_CREDITS,
        0,
        MAX_STARTER_CREDITS,
    )?;
    let validity_days = load_bounded_i32(
        "STARTER_CREDIT_VALIDITY_DAYS",
        DEFAULT_STARTER_CREDIT_VALIDITY_DAYS,
        1,
        MAX_STARTER_CREDIT_VALIDITY_DAYS,
    )?;
    Ok(StarterCreditsConfig {
        credits,
        validity_days,
    })
}

fn load_bounded_i32(name: &str, default: i32, min: i32, max: i32) -> Result<i32, io::Error> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} must be an integer between {min} and {max}"),
        )
    };
    let value = match env::var(name) {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => return Ok(default),
        Err(_) => return Err(invalid()),
    };
    let parsed = value.trim().parse::<i32>().map_err(|_| invalid())?;
    if !(min..=max).contains(&parsed) {
        return Err(invalid());
    }
    Ok(parsed)
}

fn load_sms_provider_kind() -> Result<SmsProviderKind, io::Error> {
    match env::var("SMS_PROVIDER").as_deref().map(str::trim) {
        Ok("android") => Ok(SmsProviderKind::Android),
        Ok("sms_bangladesh") => Ok(SmsProviderKind::SmsBangladesh),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "SMS_PROVIDER must be \"android\" or \"sms_bangladesh\"",
        )),
    }
}

fn load_sms_max_concurrency() -> Result<u32, io::Error> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "SMS_MAX_CONCURRENCY must be a positive integer",
        )
    };
    let value = match env::var("SMS_MAX_CONCURRENCY") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => return Ok(DEFAULT_SMS_MAX_CONCURRENCY),
        Err(_) => return Err(invalid()),
    };
    let parsed = value.trim().parse::<u32>().map_err(|_| invalid())?;
    if parsed == 0 {
        return Err(invalid());
    }
    Ok(parsed)
}

fn load_gateway_key_sha256() -> Result<[u8; 32], io::Error> {
    let invalid_hash = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "GATEWAY_API_KEY_SHA256 must contain 64 hexadecimal characters when SMS_PROVIDER=android",
        )
    };
    let value = env::var("GATEWAY_API_KEY_SHA256").map_err(|_| invalid_hash())?;
    let mut digest = [0; 32];
    hex::decode_to_slice(value, &mut digest).map_err(|_| invalid_hash())?;
    Ok(digest)
}

fn load_avatar_storage() -> Result<Option<AvatarStorageConfig>, io::Error> {
    let endpoint = match env::var("AVATAR_S3_ENDPOINT") {
        Ok(value) => parse_http_url(&value, "AVATAR_S3_ENDPOINT")?,
        Err(env::VarError::NotPresent) => return Ok(None),
        Err(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid AVATAR_S3_ENDPOINT",
            ));
        }
    };

    let public_base = parse_http_url(
        &required_setting("AVATAR_PUBLIC_BASE_URL")?,
        "AVATAR_PUBLIC_BASE_URL",
    )?;
    let bucket = required_setting("AVATAR_S3_BUCKET")?;
    if bucket == "payra-presets" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "AVATAR_S3_BUCKET must be separate from payra-presets",
        ));
    }

    Ok(Some(AvatarStorageConfig {
        endpoint,
        public_base,
        bucket,
        region: env::var("AVATAR_S3_REGION").unwrap_or_else(|_| "garage".to_owned()),
        access_key: required_setting("AVATAR_S3_ACCESS_KEY_ID")?,
        secret_key: required_setting("AVATAR_S3_SECRET_ACCESS_KEY")?,
    }))
}

fn required_setting(name: &str) -> Result<String, io::Error> {
    match env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} is required"),
        )),
    }
}

fn optional_setting(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn parse_http_url(value: &str, name: &str) -> Result<Url, io::Error> {
    let url = Url::parse(value).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid {name}: {error}"),
        )
    })?;

    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} must be an HTTP(S) URL without credentials, a query, or a fragment"),
        ));
    }

    Ok(url)
}

fn parse_https_or_loopback_url(value: &str, name: &str) -> Result<Url, io::Error> {
    let url = parse_http_url(value, name)?;
    if url.scheme() == "https" || is_loopback_host(url.host_str()) {
        Ok(url)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} must use https:// for non-local hosts"),
        ))
    }
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("localhost" | "127.0.0.1" | "[::1]"))
}
