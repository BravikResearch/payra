-- Add migration script here
ALTER TABLE sms_attempts
    ADD COLUMN provider_id TEXT NOT NULL,
    ADD COLUMN provider_ref TEXT,
    ADD COLUMN provider_error TEXT;

DROP INDEX sms_attempts_one_open_claim_idx;

CREATE UNIQUE INDEX sms_attempts_one_open_android_claim_idx
    ON sms_attempts (provider_id)
    WHERE result_status IS NULL AND provider_id LIKE 'android%';
