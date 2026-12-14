use chrono::{DateTime, Utc};

use super::encoding;

const MAX_SMS_PARTS: i32 = 5;
const MIN_LEAD_MINUTES: i64 = 2;

/// Validates the original message and returns its encoded part count.
pub(super) fn validate_message(message: &str) -> Result<i32, &'static str> {
    if message.trim().is_empty() || message.contains('\0') {
        return Err("invalid_message");
    }
    i32::try_from(encoding::part_count(message))
        .ok()
        .filter(|&parts| parts <= MAX_SMS_PARTS)
        .ok_or("message_too_long")
}

/// Scheduling uses minute precision so the first available minute matches the picker.
pub(super) fn has_send_lead_time(send_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    send_at.timestamp().div_euclid(60) >= now.timestamp().div_euclid(60) + MIN_LEAD_MINUTES
}

/// Checks the balance after locking it so a booking uses current credits and expiry.
pub(super) fn validate_credits(
    available: i32,
    expires_at: DateTime<Utc>,
    added_credits: i32,
    send_times: &[DateTime<Utc>],
    now: DateTime<Utc>,
) -> Result<(), &'static str> {
    if expires_at <= now {
        return Err("sms_credit_balance_inactive");
    }
    if send_times.iter().any(|&time| time >= expires_at) {
        return Err("send_time_outside_credit_validity");
    }
    if added_credits > available {
        return Err("insufficient_sms_credits");
    }
    Ok(())
}
