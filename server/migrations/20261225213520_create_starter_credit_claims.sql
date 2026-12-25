-- Add migration script here
CREATE TABLE starter_credit_claims (
    google_sub_hash BYTEA PRIMARY KEY
        CHECK (octet_length(google_sub_hash) = 32),
    claimed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
