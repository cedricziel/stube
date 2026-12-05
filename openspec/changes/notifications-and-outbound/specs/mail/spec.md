# Spec Delta

## Purpose

Lets modules and core crates send templated plain-text and HTML email through an operator-configured SMTP submission relay, transactionally with the data change that causes it, with rate limits and without keeping addresses or one-time links after delivery.

## ADDED Requirements

### Requirement: Capability, configuration and unconfigured instances

A module SHALL reach `Mail` only through `ctx.mail()`, which SHALL fail unless it declares `mail`. The provider SHALL always register; with `[mail] host` unset, `is_configured()` SHALL be `false` and `enqueue` SHALL fail with `NotConfigured` (503, `urn:stube:problem:mail:not-configured`). Invalid `[mail]` values SHALL fail startup naming the key, and `mail.password` SHALL be a secret supporting `_FILE`.

#### Scenario: Undeclared capability

- **WHEN** a module without `mail` in its manifest calls `ctx.mail()`
- **THEN** the call returns a capability error and nothing is queued

#### Scenario: Module starts without mail configured

- **WHEN** module `calendar` declares `mail` and the instance has no `[mail] host`
- **THEN** startup succeeds and `ctx.mail().is_configured()` is `false`

#### Scenario: Enqueue without configuration

- **WHEN** a request that needs mail, such as an invitation with an `email`, runs on an unconfigured instance
- **THEN** the response is 503 with problem type `urn:stube:problem:mail:not-configured` and no invitation and no outbox row exists

#### Scenario: Invalid configuration

- **WHEN** `[mail] security = "ssl"` is configured
- **THEN** startup fails with an error naming `mail.security`

#### Scenario: Secret not printed

- **WHEN** `[mail] password` is set and the configuration is logged or fails validation elsewhere
- **THEN** the password does not appear in any output

### Requirement: SMTP submission with mandatory TLS

The system SHALL submit mail to the configured relay with SMTP submission (RFC 6409) using `security = "starttls"` (default, port 587, STARTTLS required), `"tls"` (implicit TLS, port 465) or `"none"` (only when the host is a loopback address or `allow_plaintext` is `true`). It SHALL attempt `AUTH` only on an encrypted channel, SHALL verify the relay's certificate against the bundled roots and the optional `[mail] ca_file`, and SHALL NOT fall back to plaintext when STARTTLS is unavailable.

#### Scenario: Relay without STARTTLS

- **WHEN** `security = "starttls"` and the relay does not offer STARTTLS
- **THEN** the delivery fails with a retryable error, the credentials are never sent, and no message is submitted in plaintext

#### Scenario: Implicit TLS

- **WHEN** `security = "tls"` and the relay accepts TLS on the configured port
- **THEN** the message is submitted over that connection

#### Scenario: Certificate for another name

- **WHEN** the relay presents a certificate that does not match `host`
- **THEN** the delivery fails with a retryable error and nothing is submitted

#### Scenario: Plaintext refused for a remote host

- **WHEN** `security = "none"` with `host = "smtp.example.org"` and `allow_plaintext = false`
- **THEN** startup fails naming `mail.security`

#### Scenario: Plaintext allowed for a local sink

- **WHEN** `security = "none"` and `host = "127.0.0.1"`
- **THEN** startup succeeds and messages are submitted without TLS

### Requirement: Message format

Each message SHALL have one recipient and be an RFC 5322 message with `From` set to `[mail] from`, `Date`, a unique `Message-ID` at the host of `server.public_url`, `MIME-Version`, `Auto-Submitted: auto-generated`, an RFC 2047-encoded `Subject` when needed, and a UTF-8 `multipart/alternative` body of a `text/plain` then a `text/html` part. Recipients SHALL have an ASCII local part and an IDNA-encoded domain.

#### Scenario: Both bodies present

- **WHEN** a message is delivered
- **THEN** the submitted data contains one `text/plain` and one `text/html` alternative with the same call to action, and the headers listed above

#### Scenario: Non-ASCII subject

- **WHEN** a rendered subject contains `ü`
- **THEN** the `Subject` header is an RFC 2047 encoded word that decodes to the original

#### Scenario: SMTPUTF8 address refused

- **WHEN** a module enqueues a message to `jörg@example.org`
- **THEN** `enqueue` fails with `InvalidRecipient`, mapped to 400 with problem type `urn:stube:problem:validation` pointing at the recipient field, and nothing is queued

#### Scenario: Header injection through a variable

- **WHEN** a variable used in the subject contains `"x\r\nBcc: victim@example.org"`
- **THEN** the subject contains the text with the line break replaced by a space and the message has no `Bcc` header

#### Scenario: One recipient

- **WHEN** a caller supplies two recipients
- **THEN** the SDK type rejects it at compile time, and the WIT guest interface accepts exactly one address

### Requirement: Template contributions

A `MailTemplate` SHALL carry `id` (`<module>.<name>`, `core.*` only from the core), `subject`, `text`, `html` and typed variables (`Text` or `Url`). Startup SHALL fail for an undeclared placeholder, an unused variable, a subject with a line break, a duplicate id, or an HTML placeholder inside a tag whose variable is not `Url`. The core SHALL provide `core.invitation`, `core.notification` and `core.test`.

#### Scenario: Text variable inside an attribute

- **WHEN** a module contributes a template with `<a href="{{label}}">` where `label` is a `Text` variable
- **THEN** startup fails naming the template and the variable

#### Scenario: Foreign template prefix

- **WHEN** module `photos` contributes template `files.share`
- **THEN** startup fails naming the module and the id

### Requirement: Template rendering

Rendering SHALL insert `Text` values raw into `text` and `subject` and HTML-escaped into `html`, and SHALL accept a `Url` value only as an `http` or `https` URL of at most 2048 characters without userinfo. `enqueue` SHALL fail with `UnknownTemplate` or `InvalidVariables` for an unknown template or a missing or extra variable.

#### Scenario: HTML escaping

- **WHEN** `core.invitation` is rendered with `household_name` = `<script>alert(1)</script>`
- **THEN** the HTML part contains `&lt;script&gt;alert(1)&lt;/script&gt;` and the text part contains the original characters

#### Scenario: Script URL refused

- **WHEN** a mail is enqueued with `invite_url` = `javascript:alert(1)`
- **THEN** `enqueue` fails with `InvalidVariables` and nothing is queued

#### Scenario: Unknown template

- **WHEN** a caller enqueues template `calendar.unknown`
- **THEN** `enqueue` fails with `UnknownTemplate`

#### Scenario: Wrong variable set

- **WHEN** a caller omits a declared variable or passes an undeclared one
- **THEN** `enqueue` fails with `InvalidVariables` naming the variable

### Requirement: Transactional outbox with sealed content

`Mail::enqueue` SHALL write an outbox row and the delivery job in the caller's `HouseholdTx`, so a rollback sends nothing. The recipient and variables SHALL be stored sealed under the master key, cleared in the transaction that records `sent` or a permanent failure, and the row deleted `outbox_retention_days` (default 7) after it finished. The same `template` and `dedup_key` SHALL return the existing mail id and queue nothing more.

#### Scenario: Rolled-back transaction

- **WHEN** a module enqueues a mail and its transaction rolls back
- **THEN** no outbox row and no job exist and the relay receives nothing

#### Scenario: Content not readable from the database

- **WHEN** a queued row is read directly from the database
- **THEN** the recipient address and variables are not present in clear text

#### Scenario: Content wiped after delivery

- **WHEN** a message has been delivered
- **THEN** its row has status `sent` and no sealed content

#### Scenario: Duplicate enqueue

- **WHEN** two enqueues use the same template and `dedup_key`
- **THEN** exactly one message is delivered

#### Scenario: Household isolation

- **WHEN** household B's transaction queries `core.mail_outbox`
- **THEN** it sees no row of household A

### Requirement: Rate limits and pacing

`enqueue` SHALL refuse with `RateLimited` when the household has queued `household_per_hour` (default 100) messages in the last hour or the same recipient has received `recipient_per_day` (default 5) in the last day within the household. `RateLimited` SHALL map to 429 with problem type `urn:stube:problem:rate-limited` and `Retry-After`. Delivery SHALL be paced to at most `send_per_minute` (default 60) submissions per minute without dropping messages.

#### Scenario: Household limit reached

- **WHEN** the household has 100 messages in the last hour and a module enqueues another
- **THEN** `enqueue` fails with `RateLimited` and writes nothing

#### Scenario: Recipient limit reached

- **WHEN** one recipient has had five messages in the last day and a sixth is enqueued
- **THEN** it fails with `RateLimited`

#### Scenario: Limit surfaces as 429 on an explicit action

- **WHEN** an invitation with an `email` is created while the recipient limit is reached
- **THEN** the response is 429 with problem type `urn:stube:problem:rate-limited` and a `Retry-After` header and no invitation exists

#### Scenario: Pacing

- **WHEN** 200 messages are queued and `send_per_minute` is 60
- **THEN** at most 60 are submitted in any minute and all 200 are eventually delivered

### Requirement: Delivery and retry classification

Delivery SHALL run as job `core.mail-send` (queue `mail`, at most 6 attempts). `2xx` SHALL mark the mail `sent`; `4xx`, connection, timeout and TLS-handshake errors SHALL retry with backoff; `5xx` replies and authentication failures SHALL fail permanently without retry, recording `smtp-rejected`, `recipient-rejected` or `smtp-auth-failed`; exhausted attempts SHALL record `retries-exhausted`. Bounces and DSNs SHALL NOT be processed.

#### Scenario: Transient failure

- **WHEN** the relay answers `451` to the first attempt and `250` to the second
- **THEN** the mail ends `sent` with two attempts

#### Scenario: Permanent rejection

- **WHEN** the relay answers `550` to the recipient
- **THEN** the mail ends `failed` with `error_code` `recipient-rejected` after one attempt

#### Scenario: Retries exhausted

- **WHEN** the relay is unreachable for every attempt
- **THEN** the mail ends `failed` with `error_code` `retries-exhausted` after six attempts

#### Scenario: Authentication failure

- **WHEN** the relay rejects the credentials
- **THEN** the mail ends `failed` with `error_code` `smtp-auth-failed` and the password does not appear in any log

#### Scenario: Deleted household

- **WHEN** a household is deleted while its messages are queued
- **THEN** its outbox rows are removed by the purge job and no further attempt is made for it

### Requirement: Admin mail status

`GET /api/v1/admin/mail` SHALL return to an instance admin `{configured, host, port, security, from, counts, last_error_code}`, where `counts` holds `queued`, `sent` and `failed` for the last 24 hours across households, and SHALL NOT return credentials. The route SHALL be REST-only.

#### Scenario: Status without secrets

- **WHEN** an instance admin calls `GET /api/v1/admin/mail`
- **THEN** the response is 200 with the fields above and no password

#### Scenario: Member denied

- **WHEN** a household member without `instance:admin` calls `GET /api/v1/admin/mail`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Not an MCP tool

- **WHEN** an MCP client lists tools
- **THEN** no tool exposes mail status or the test endpoint

### Requirement: Admin test mail

`POST /api/v1/admin/mail/test` SHALL require an instance admin with step-up (authentication within 10 minutes), send `core.test` synchronously to the caller's own verified address only, and answer `{status: "sent"}`. A delivery failure SHALL answer 502 `urn:stube:problem:mail:delivery-failed` with `reason` in `connect`, `tls`, `auth`, `rejected`, `timeout`.

#### Scenario: Test mail needs step-up

- **WHEN** an instance admin whose last authentication was 30 minutes ago calls `POST /api/v1/admin/mail/test`
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required`

#### Scenario: Test mail goes to the caller only

- **WHEN** an instance admin with a verified email calls the endpoint with a body that names another address
- **THEN** the body is rejected with 400 `urn:stube:problem:validation` and no mail is sent

#### Scenario: Admin without a verified email

- **WHEN** an instance admin with no verified email calls the endpoint
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

#### Scenario: Relay failure

- **WHEN** the relay refuses the connection
- **THEN** the response is 502 with problem type `urn:stube:problem:mail:delivery-failed` and `reason` `connect`

#### Scenario: Unconfigured test

- **WHEN** the endpoint is called on an unconfigured instance
- **THEN** the response is 503 with problem type `urn:stube:problem:mail:not-configured`

#### Scenario: Retried test

- **WHEN** `POST /api/v1/admin/mail/test` is retried with the same `Idempotency-Key`
- **THEN** exactly one mail is sent and the stored response is returned

### Requirement: Invitation emails

When `POST /api/v1/household/invitations` carries an `email`, the invitation and one `core.invitation` outbox row SHALL be created in the same transaction, the template SHALL receive the household name, the inviter's display name, the invitation URL and its expiry, and the response SHALL include `email: "queued"`. The invitation URL SHALL appear only in the sealed outbox content and the idempotent sealed response, never in logs or in `core.jobs` payloads.

#### Scenario: Invitation with an email

- **WHEN** an admin creates an invitation with `email` `ann@example.org` on a configured instance
- **THEN** the response is 201 with `email: "queued"` and the delivered message contains the one-time invitation URL

#### Scenario: Guest cannot invite

- **WHEN** a `guest` calls `POST /api/v1/household/invitations` with an `email`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no mail is queued

#### Scenario: Retried creation

- **WHEN** the creation is retried with the same `Idempotency-Key`
- **THEN** exactly one invitation and one email exist

#### Scenario: Invalid address

- **WHEN** the `email` is `not-an-address`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/email` and no invitation exists

#### Scenario: Link not in job payloads

- **WHEN** an invitation email is queued
- **THEN** no row of `core.jobs` contains the invitation URL or token
