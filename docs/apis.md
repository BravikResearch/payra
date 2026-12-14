# Payra API reference

## Implemented Payra server routes

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/health` | Check PostgreSQL connectivity. Returns `200` when reachable and `503` otherwise. |
| POST | `/api/auth/google` | Sign in with a Google authorization code and a browser public key. Checks `beta_access` when `BETA_RESTRICTED=true`, sets session cookies, and returns session metadata. |
| POST | `/api/auth/refresh` | Verify the signed browser proof, rotate session cookies, and return updated session metadata. |
| POST | `/api/auth/logout` | Verify the signed browser proof, end the current login, and clear its cookies. |
| POST | `/api/beta/waitlist` | Public beta access request (`{ email, name?, note? }`). Upserts a `pending` row in `beta_access` without mutating approved/rejected entries. |
| GET | `/api/profile` | Return the signed-in account’s profile. |
| PATCH | `/api/profile` | Update the account name, cover preset, or both. Returns the saved profile. |
| GET | `/api/profile/covers` | List the available cover presets. |
| PUT | `/api/profile/avatar` | Upload raw JPEG, PNG, or WebP bytes. Returns the updated profile. |
| POST | `/api/profile/deletion` | Issue a short-lived account deletion nonce for the current session. |
| DELETE | `/api/profile` | Verify the nonce and signed browser proof, delete the account and its session and SMS records, and clear its cookies. |
| GET | `/api/sms/credits/balance` | Return the signed-in account’s available SMS credits and expiry. |
| GET | `/api/sms/analytics` | Return daily SMS outcomes and upcoming queued totals for the signed-in account. |
| GET | `/api/sms/recipients` | List the signed-in account’s saved recipients. |
| POST | `/api/sms/recipients` | Save a phone number with an optional name. |
| PATCH | `/api/sms/recipients/{recipient_id}` | Update the signed-in account’s saved recipient. |
| DELETE | `/api/sms/recipients/{recipient_id}` | Remove a saved recipient from the signed-in account’s list. |
| GET | `/api/sms/jobs` | List the signed-in account’s jobs, 10 per page. |
| POST | `/api/sms/jobs` | Save one job per recipient and send time in a single transaction. |
| PATCH | `/api/sms/jobs/{job_id}` | Edit the message or send time of an owned queued job. |
| DELETE | `/api/sms/jobs/{job_id}` | Permanently remove an owned job and its attempt while it is not sending. |
| GET | `/api/tokens` | List the signed-in account’s active Personal Access Tokens and per-account cap. |
| POST | `/api/tokens` | Create a named Personal Access Token (`payra_…`, returned once) for MCP access. |
| DELETE | `/api/tokens/{token_id}` | Revoke an owned Personal Access Token immediately. |
| POST | `/mcp` | Stateless Streamable HTTP JSON-RPC 2.0 Remote MCP server authenticated via Personal Access Token. |
| WebSocket | `/api/sms/gateway/ws` | Mounted only when `SMS_PROVIDER=android`. Authenticates Android and delivers `work_available` notices. |
| POST | `/api/sms/gateway/jobs/claim` | Mounted only when `SMS_PROVIDER=android`. Returns Android's outstanding assignment or claims one due SMS job. |
| POST | `/api/sms/gateway/jobs/{job_id}/result` | Mounted only when `SMS_PROVIDER=android`. Saves Android's send outcome and acknowledges the reported attempt. |

See [authentication and account profile](auth.md) for request bodies, responses, and authentication rules.

### Browser SMS

Browser SMS routes require the signed-in account's access JWT. Writes also
check the active session and use the shared browser Origin rules.

`GET /api/sms/credits/balance` returns `200 OK` with `{ available_credits,
reserved_credits, expires_at }` and `Cache-Control: no-store`. The expiry is an
RFC 3339 timestamp. With no unexpired balance, both credit counts are `0` and
the expiry is `null`.

`GET /api/sms/analytics` accepts `period=today|week|month` and defaults to
`week`. The response contains `activity: [{ date, sent, issues }]` for the
selected period and `upcoming: [{ date, queued }]` for tomorrow through the
following six days. Dates use calendar days in `Asia/Dhaka` and are
grouped by the job’s scheduled date. Days without activity contain zeros.
Issues include final failed, partial, unknown, and expired jobs, including
queued jobs whose deadline has passed. Invalid periods return
`400 invalid_sms_analytics_query`.

`GET /api/sms/jobs` returns `200 OK` with `{ page, total, jobs }` and
`Cache-Control: no-store`. Each job is `{ id, recipient: { phone, name },
message, send_at, status }`. `send_at` is an RFC 3339 timestamp. The job stores
the phone number. The name comes from the account’s current contact with that
number and is `null` when the contact is missing or unnamed.

| Query parameter | Behavior |
| --- | --- |
| `page` | Positive page number; defaults to `1`. Each page has up to 10 jobs. |
| `q` | Case-insensitive substring of the message or saved contact name, or a phone-number substring. Surrounding whitespace is ignored. Maximum 1,000 characters after trimming. |
| `status` | `queued`, `sending`, `sent`, `failed`, `partial`, `unknown`, or `expired`. |
| `prefix` | A Bangladeshi mobile prefix from `013` to `019`. |
| `sort` | `newest` (default, by creation time), `recipient_asc`, `recipient_desc`, `scheduled_at_asc`, or `scheduled_at_desc`. |

Filters combine before sorting and pagination. `total` counts all filtered
jobs, including when the requested page is past the end and `jobs` is empty.
The list omits cancelled jobs. Queued jobs at or past `send_by` return as
`expired` and match the Expired filter without changing stored status. Invalid
parameters return `400 invalid_sms_jobs_query`; a database failure returns
`503 sms_jobs_unavailable`.

`POST /api/sms/jobs` accepts `{ message, recipient_ids, send_times }`. The
message must be nonblank and fit within five encoded SMS parts. Recipient IDs
must be unique and belong to the signed-in account. Supply one to five RFC 3339
timestamps in distinct minutes, at least 2 minutes ahead at minute precision.
Payra copies each contact's current number into the jobs and saves one job per
recipient and send time. Each job reserves one credit per encoded SMS part.
Payra locks the active credit balance, checks that every send time is before its
expiry, then moves the total from available to reserved in the same transaction
that inserts the jobs. A rejected request leaves the queue and balance intact.
A successful save returns `201 Created` with `{ job_ids }`.

Credit checks return `422 sms_credit_balance_inactive` when there is no active
balance, `422 insufficient_sms_credits` when the total exceeds the available
balance, or `422 send_time_outside_credit_validity` when a send time reaches or
passes the balance expiry.

`PATCH /api/sms/jobs/{job_id}` accepts `message`, `send_at`, or both. The job
must still be queued and within its send window. The message follows the same
five-part limit as scheduling. A new send time must be at least 2 minutes ahead
at minute precision. It becomes both `send_at` and `next_attempt_at`, with
`send_by` six hours later. The scheduler is notified on commit when the time
changes. The recipient and any existing attempt are retained. A reserved job
charges or releases the part-count difference against its original balance in
the same transaction. A new send time must be before that balance expires.
Existing jobs created before credit reservations retain their original charge,
and a new send time on those jobs must be before the current balance expires.
Credit rejections use the same `422` codes as scheduling. Success returns
`204 No Content`. An ineligible job returns `409 sms_job_not_queued`. A missing
job or a job owned by another account returns `404 sms_job_not_found`.

`DELETE /api/sms/jobs/{job_id}` returns `204 No Content` after deleting the job
and its attempt. It returns `409 sms_job_sending` while the gateway is sending
and `404 sms_job_not_found` if the job is missing or belongs to another account.
Deleting a queued job releases its reservation and wakes the scheduler on
commit. Deleting a settled job leaves the balance unchanged.

**Delete selected** confirms once, then calls the same DELETE route for each
selected job on the current page. Each deletion succeeds or fails independently.
If a claim wins the race, the sending job stays in the list and the successful
deletions still take effect.

**Reschedule** prefills a new draft from a failed, partially sent, unknown,
or expired job. If the phone number is missing from saved contacts, the draft
offers to add it. Saving the draft uses `POST /api/sms/jobs` to create a new job.

`GET /api/sms/recipients` returns all of the account's saved `{ id, phone, name }`
entries ordered by phone. The Schedule SMS picker handles search and pagination
locally.

Each account can save up to 30 recipients. `POST /api/sms/recipients` accepts
`{ phone, name? }` and returns `201` for a newly saved recipient, or `409` with
`sms_recipient_limit_reached` for a new number at the limit. Saving a number
already on the list still returns `200` with the existing recipient.

`PATCH /api/sms/recipients/{recipient_id}` accepts `phone`, `name`, or both. Omitted fields keep their current values. A `null` or blank name clears it. A supplied phone must be a valid Bangladeshi mobile number. The route requires an active session and returns `200 OK` with `{ id, phone, name }`. It returns `404` for an unavailable recipient and `409` if another recipient on the account already uses that number. Existing jobs keep the number saved when they were scheduled.

`DELETE /api/sms/recipients/{recipient_id}` requires an active session and returns `204 No Content` after removing the recipient. An unavailable recipient returns `404`. Existing jobs keep the number saved when they were scheduled.

### Personal Access Tokens

Personal Access Token routes sit inside the browser access-JWT and Origin
middleware. Writes also lock the account and verify the active session.

- `GET /api/tokens` returns `200 OK` with `Cache-Control: no-store` and
  `{ tokens: [{ id, name, token_prefix, last_used_at, created_at }], max_tokens }`.
  Only active (unrevoked) tokens are listed, newest first; raw secrets and
  hashes are never returned.
- `POST /api/tokens` accepts `{ name }` (trimmed, 1–60 characters, no control
  characters). It generates 32 random bytes as `payra_<64 hex>`, stores only its
  SHA-256 hash and 12-character `token_prefix`, enforces a cap of **10 active
  tokens** per account (`409 api_token_limit_reached`), and returns
  `201 Created` with `Cache-Control: no-store` and `{ token, api_token }`. The
  plaintext `token` is never shown again.
- `DELETE /api/tokens/{token_id}` sets `revoked_at` on the owned active token
  and returns `204 No Content` (or `404 api_token_not_found`).

### Remote MCP Server (`POST /mcp`)

`POST /mcp` is mounted directly on the API server outside browser CORS,
`Origin`, and cookie middleware (the same isolation pattern as the Android
gateway). Every request requires `Authorization: Bearer payra_<64 hex>` (64 KiB
body limit); missing, malformed, or revoked tokens return `401 Unauthorized`.
Matching tokens refresh `last_used_at` at most once every 5 minutes to avoid
write contention.

The endpoint implements stateless **Streamable HTTP JSON-RPC 2.0** (one request
per `POST /mcp`; JSON-RPC batch arrays return `-32600`). Notifications with no
`id` (such as `notifications/initialized`) return `202 Accepted` with an empty
body. Supported methods: `initialize` (negotiates `2025-06-18`, `2025-03-26`, or
`2024-11-05`), `ping`, `tools/list`, and `tools/call`. Responses set
`Cache-Control: no-store`.

All tools run strictly against the authenticated token's `account_id` (never an
agent-supplied account ID) and share the same SMS service functions, validation,
and credit rules as the browser API. Write tools lock both the `accounts` row
and the active `api_tokens` row (`FOR SHARE`) inside the transaction so a
revoked token cannot finish an in-flight write. Domain/validation errors return
MCP `{ content: [{ type: "text", text }], isError: true }` so the AI agent can
read the error code and recover.

| Tool | Kind | Behavior |
| --- | --- | --- |
| `get_credit_balance` | Read | Returns `{ available_credits, reserved_credits, expires_at }`. |
| `get_analytics` | Read | Daily activity and upcoming queued counts for `period` (`today` \| `week` \| `month`). |
| `list_contacts` | Read | Lists saved `{ id, phone, name }` contacts for the account. |
| `save_contact` | Write | Saves a Bangladesh mobile number (`phone`, optional `name`) or returns the existing contact. |
| `list_messages` | Read | Paginated messages with optional `page`, `q`, `status`, `prefix`, and `sort`. |
| `schedule_sms` | Write | Schedules `message` to saved `recipient_ids` at 1–5 future UTC `send_times` (saved contacts only; 5-part max, 2-min lead, atomic credit reservation). |
| `edit_sms` | Write | Updates `message` and/or `send_at` on an owned queued `job_id`. |
| `delete_sms` | Write | Deletes an owned non-sending `job_id` and refunds reserved credits if queued. |

### Android gateway

The three `/api/sms/gateway/*` routes are mounted **only** when
`SMS_PROVIDER=android` (with `GATEWAY_API_KEY_SHA256` required at startup). When
`SMS_PROVIDER` selects an outbound HTTP provider (to be added once provider API
access is approved), these routes are not registered (`404 Not Found`) and no
Android Postgres listener runs.

When enabled, the gateway sends `Authorization: Bearer <key>` on the WebSocket
handshake and both HTTP calls. Payra verifies the SHA-256 digest in constant
time against `GATEWAY_API_KEY_SHA256` and returns `401` for a missing or
incorrect key.

`POST /api/sms/gateway/jobs/claim` uses the same gateway key. It returns `200 OK` with `{ id, attempt, to, text }` or `204 No Content` when no job qualifies. An outstanding assignment for `provider_id = "android"` is returned with the same attempt number so the phone can recover a lost claim reply. A new claim picks the earliest due `next_attempt_at` within `send_by` (`FOR UPDATE SKIP LOCKED`), marks the job `sending`, and records its attempt tagged `provider_id = "android"` before returning it.

`POST /api/sms/gateway/jobs/{job_id}/result` accepts `{ attempt, status }`. Status is `sent`, `failed`, `partial`, or `unknown`. Payra commits the result before returning `200 OK` with `{ id, attempt }`. A matching replay receives the same acknowledgment. If the job is gone, Payra returns the acknowledgment so the phone can clear its pending report. An existing job with no attempt gets `404`. A stale attempt or conflicting result gets `409`.

Payra allows two total attempts. It requeues a `failed`, `partial`, or `unknown` first attempt for 15 minutes later if that time is before `send_by`. Requeueing and saving the outcome share a row-locked transaction that wakes the scheduler on commit. The next claim increments the attempt on the same row and clears the previous result, `provider_ref`, and `provider_error`. *(For outbound HTTP providers, permanent rejections skip retries and settle immediately as `failed` with a credit refund.)*

Retries reuse the original reservation. A final `sent` consumes it. A final
`failed`, `partial`, or `unknown` releases it in the result transaction, and a
matching replay acknowledges the same result. The scheduler expires unclaimed
jobs at `send_by` and releases their reservations even when the phone is
offline. Released credits return to their original balance while it is active.

## Android gateway routes in the Bun mock

| Method | Current path | Purpose |
| --- | --- | --- |
| GET | `/` | Confirm the Bun mock is running. |
| WebSocket | `/gateway` | Deliver `work_available` notices. |
| POST | `/jobs/claim` | Return one assignment as `{ id, attempt, to, text }`, or `204 No Content` when the queue is empty. |
| POST | `/jobs/{job_id}/result` | Save the phone’s result and acknowledge it with `{ id, attempt }`. |

These are the routes used for the earlier Bun mock tests.

## Deferred: Safe retries for Schedule SMS

If `POST /api/sms/jobs` commits but the browser loses the response, submitting again can create duplicate jobs. When the outcome is unclear, the form should say it couldn’t confirm the schedule.

The browser will generate one UUID per submission and reuse it when retrying the same request. Payra will save the account-scoped UUID and a request fingerprint in the same transaction as the jobs. A matching retry can return **Already scheduled** without creating more jobs. Reusing the UUID with different input returns `409 Conflict`. The submission record does not need to store job IDs.
