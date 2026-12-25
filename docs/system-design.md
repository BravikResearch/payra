# SMS scheduling SaaS system design

Payra lets customers sign in with Google, save contacts, and schedule SMS in
Bangladesh. Scheduled jobs are delivered through a pluggable SMS provider
selected via `SMS_PROVIDER`—currently a dedicated Android SIM gateway
(`android`), with parallel HTTP provider dispatch primitives ready to wire once
third-party SMS API access is approved. Customers can browse their message
history; buying credits through bKash or Nagad is planned.

See the [architecture](architecture.md) for the Axum modules, SQL transactions, deployment, and build milestones.

## Current implementation boundary

Google sign-in (with one-time free starter credits tracked in
`starter_credit_claims`), browser-key-bound sessions, and
profile management are in use. The scheduling form saves account-scoped jobs.
The Rust scheduler and pluggable provider layer implement Android pull delivery
(`android`), result settlement, eligible retries, and library primitives for
parallel HTTP dispatch with 2-minute stuck-attempt recovery. An end-to-end send
was verified on a real phone, including receipt of the SMS and acknowledgment
of the gateway's report.

**Messages** reads account-scoped jobs, 10 per page, with search, status and
phone-prefix filters, sortable columns, and a details drawer. Failed, partially
sent, unknown, and expired jobs can open a new Schedule SMS draft one at a time.
Users can edit a queued job’s message and send time, or delete eligible jobs
individually or through the current page’s checkboxes. **Connect with AI**
(`/connect-ai`) lets users manage Personal Access Tokens and connect any
MCP-compatible AI client directly to Payra's built-in `POST /mcp` server to read
credits, analytics, contacts, and messages or save contacts and
schedule/edit/delete SMS through the exact same account-scoped validation and
credit rules. New accounts receive one-time free starter credits (default 10,
valid 90 days), and additional credits are requested manually by email while
online payments, consent, and carrier delivery receipts remain planned.

## Frontend navigation and loading

The sidebar order is **Schedule SMS** (`/messages/new`), **Messages**
(`/messages`), **Analytics** (`/analytics`), **Buy Credits** (`/billing`), and
**Connect with AI** (`/connect-ai`).
Analytics is a page shell. Buy Credits shows credit packs and opens an email
top-up modal while online checkout is planned. Contacts are managed within Schedule SMS, and the account
menu opens the profile modal. The pathless `_protected`
layout shares the sidebar, theme control, and logout. There is no dashboard URL
prefix. Header integration and mobile navigation are deferred. See
[frontend ownership](architecture.md#ui-layout).

The client checks local browser-session metadata before entering the protected
layout. Once inside, the account area independently loads `GET /api/profile`
with a skeleton, email, or unavailable/retry state. Schedule SMS fetches the
full saved-contact list into TanStack Query and searches/paginates 10 contacts
per page locally. The account can save up to 30 contacts.

Missing/expired access uses the shared lock/recheck/signed-refresh/retry flow. Terminal auth failures use one shared Query/Mutation handler for cache cleanup/login navigation. Network/server failures stay local and retryable, while Query can pause work offline; they do not force logout. Backend JWT verification—not layout grouping or IndexedDB—is the security boundary. The current sidebar exposes no fake users/counts or persisted settings; workspace/settings/support actions are not product functionality yet.

## Planned first release

| Area | Behavior |
| --- | --- |
| Accounts | The first Google sign-in creates a personal account. Each account owns its recipients, schedules, orders, and credit balance. |
| Scheduling | Each submission can select multiple recipients and up to five send times. Each recipient/time pair creates an SMS job. Queued jobs support message and time edits. Jobs outside the Sending status support permanent deletion. |
| Bundles | One-time purchases with configurable credits, price, and validity. A purchase before expiry extends the active balance and rolls over remaining credits. A purchase after expiry starts a fresh balance. |
| Payments | Customers pay in BDT through bKash or Nagad on hosted checkout. A verified payment grants credits. |
| Status | Messages shows each job's current status, with the gateway's send result separate from any future carrier delivery receipt. |

The pack catalog shows 20 credits for ৳10 and 40 credits for ৳20 with
365-day validity. Top-ups are currently fulfilled manually by email while
online checkout is planned.

One credit covers one SMS segment. The schedule editor shows the encoded cost
while typing, and the server checks the encoded part count.
Bangla, emoji, and some punctuation can change how much text fits in one
segment. [SMS encoding and segmentation](https://www.twilio.com/docs/glossary/what-sms-character-limit)

A birthday greeting and an appointment reminder use the same scheduler. Yearly repetition is a later milestone. Each occurrence will create its own scheduled message and reserve a credit when it is queued.

## Account sessions

Customers click **Continue with Google** and choose an account in Google's popup. Payra exchanges/verifies the authorization code server-side, creates/reuses the account, binds a new session to the browser public key, and opens **Schedule SMS** (`/messages/new`) after saving the local session/key metadata. The sidebar then fetches the account's real email independently.

Access lasts 10 minutes; refresh has a 30-day inactivity deadline capped by a 90-day absolute deadline. Tabs on the same React origin serialize login/refresh/logout through Web Locks and share cookies/IndexedDB. Each browser/device signs in separately. Logout ends refresh for one login and synchronizes mounted account views via session-ended notices. Already-issued copied access JWTs may remain usable until expiry. Strict refresh reuse detection can require a new login after a lost committed response; there is no replay grace. See [authentication](auth.md) for contracts and recovery.

```mermaid
flowchart LR
    Login["Click Continue with Google"] --> Google["Choose a Google account"]
    Google --> Active["Use Payra"]
    Active -->|Access expires| Refresh["One tab refreshes"]
    Refresh -->|Refresh succeeds| Active
    Refresh -->|Session expired or revoked| Login
    Active -->|Log out| Login
```

## Scheduling rules

### Implemented

- Choose saved recipients, write an SMS of up to five encoded parts, and pick
  one to five distinct send times at least 2 minutes ahead at minute
  precision. The picker uses `Asia/Dhaka`; the API receives absolute
  timestamps and stores `timestamptz` values. There is no per-account time zone
  preference yet.
- Payra validates that every selected contact belongs to the signed-in account.
  It saves the entire batch together and copies the recipients' phone numbers to
  the jobs. Editing or removing a contact leaves previously scheduled jobs intact.
- Each job can be claimed within six hours of its scheduled time. Editing the
  time on a queued job resets that window and the next attempt time. An
  automatic retry moves only `next_attempt_at`. See the
  [dispatch flow](architecture.md#sms-scheduling-and-dispatch).

### Planned

- Save a customer time zone preference and store the selected IANA zone with
  each schedule. If a local time occurs twice, ask the customer to pick an
  offset. If it does not occur, ask for another time.
- Queue only for an active, opted-in recipient. Record consent for the account
  and phone number, require new consent after a number change, and check
  opt-outs again before dispatch.
- Recheck consent on edits and apply credit adjustments atomically once the
  consent and credit features are in place.
- Add a submission key so a retry after an unconfirmed save cannot duplicate
  jobs. See [safe retries](apis.md#deferred-safe-retries-for-schedule-sms).

## Credit lifecycle

The credit balance stores available and reserved totals. Each scheduled job
records its balance ID and held credits. Changes to a job and its balance
commit in one PostgreSQL transaction.

| Event | Available change | Reserved change |
| --- | ---: | ---: |
| Queue a job costing `n` parts | −n | +n |
| Change the queued message cost by `d` parts | −d | +d |
| Provider/gateway reports `sent` | 0 | −n |
| Queued job deleted or expired, permanent rejection, or final `failed`, `partial`, or `unknown` | +n while the original balance is active | −n |
| Job is waiting for a retry or a send result | 0 | 0 |

For example, a 25-credit balance becomes 22 available and three reserved
after scheduling three one-part messages. Deleting one before it sends leaves
23 available and two reserved. The other jobs retain their reservations
through retries. A replay of a saved gateway result leaves the balance intact.

Purchase grants, payment reversals, and an append-only credit ledger are
future payment work.

## Payment lifecycle

No payment routes or checkout integrations are implemented yet.

1. Create a pending order with the account, bundle code, credit count, price in BDT minor units, and a unique merchant transaction ID. Snapshot the amount and quantity so catalog edits do not change an existing order.
2. Create a hosted checkout session and redirect the customer. After checkout, Axum directs the customer back to the React order page. The page reads the order status through the account-scoped API.
3. The backend validates the gateway notification or checks the order through the gateway API. It matches the transaction ID, gross order amount, currency, and accepted status. A gateway risk flag keeps the order under review.
4. In one database transaction, finalize the verified order, append the credit grant, and update the balance. Duplicate or concurrent confirmations resolve to the same purchase. Reconcile older pending orders if a notification is delayed or missed.

SSLCOMMERZ is the sandbox payment candidate. Confirm that both bKash and Nagad
are enabled for the live merchant account. [SSLCOMMERZ payment channels](https://sslcommerz.com/pricing/),
[SSLCOMMERZ integration and validation](https://developer.sslcommerz.com/doc/v4/)

## Message lifecycle

```mermaid
stateDiagram-v2
    [*] --> Queued: schedule saved
    Queued --> Sending: active provider claims due job
    Sending --> Queued: retryable 1st attempt (failed/partial/unknown), retry in 15 min
    Sending --> Sent: provider accepted or all SIM parts sent
    Sending --> Failed: permanent rejection (0 retries) or final failure
    Sending --> Partial: Android partial send without another retry
    Sending --> Unknown: unknown outcome (or >2m crash recovery) without another retry
```

`sent` means the HTTP provider accepted the SMS or Android reported send success
for every SMS part. Payra does not receive carrier delivery receipts. Permanent
HTTP rejections (`Rejected`, such as invalid number or message too long) stop
immediately with `failed` and refund credits. For `failed`, `partial`, and
`unknown` (including HTTP attempts stuck >2 minutes after a crash), Payra allows
two total attempts—requeueing the first attempt 15 minutes later if it fits
inside the six-hour `send_by` window, and refunding credits if it still does not
succeed. Retrying a `partial` or `unknown` outcome prioritizes delivery over the
small chance of repeating an SMS that already went out.

The schema also allows `cancelled` and `expired`. The Messages API returns
**Expired** for an overdue queued job at read time. That job stays `queued` in
PostgreSQL and is no longer eligible for a claim. Messages omits cancelled jobs.

## Launch checks

These are release acceptance criteria. See
[auth/profile manual checks](auth.md#manual-verification) and
[gateway release checks](android-gateway.md#local-testing-and-release-work).
Billing and consent checks become runnable as those features
are built.

- Two customers can sign in using the Google button, and each can access only their own recipients, orders, balances, and messages. A repeat sign-in with the same Google account reuses the existing Payra account.
- Two tabs with expired access share one refresh. A refresh cookie sent without the registered browser key fails. Proofs cover method, exact URL, timestamp, session ID, and the cookie token's SHA-256 hash. The counter stays in the signed refresh JWT/database. A used refresh token with a valid recent matching proof revokes its session, including an exact duplicate of an accepted request. An old proof paired with a newer token fails without revocation. See [manual checks](auth.md#manual-verification).
- Logout works after access expiry and blocks subsequent refreshes for that login. Credit reservations check for an active session.
- Both wallets complete a real test checkout after sandbox testing. Duplicate confirmations grant one bundle. Cancelled payments and mismatched amounts grant zero credits.
- With one credit left, two concurrent scheduling requests produce one scheduled text. Deleting it before it sends restores the credit once.
- A test SMS reaches an opted-in phone. An opted-out recipient results in zero provider submissions. Accounts and the application have send limits.
- Restarting the deployed services preserves schedules, jobs, and balances.
  Queued jobs resume within their send window, and Android recovers its
  outstanding assignment or pending report after restart.
