# Design

## Context

core-foundation reserves `notify`, `mail` and `http_outbound` as capability names whose providers "have no owning change yet" (design D2, Open Questions), and its walkthroughs show Calendar failing closed because of it. This change supplies the three providers. It builds on:

- core-foundation: `Capability`, `Hosts`, the typed `Contributions` registry and `CoreModule` (D2, D3), `ModuleCtx` accessors and `ModuleCtxBuilder::service` (D4), `HouseholdTx`/`InstanceTx` and the RLS helpers (D5), forward-only migrations (D6), `Problem` (D8), sectioned configuration with secrets (D9), `Sealer` (D10), discovery (D12), `ObjectResolver` and `POST /objects/resolve` (D15).
- api-gateway: `RouteSpec`/`RouteMeta`, `Idempotency`, sealed cursors, rate limiting. jobs-and-events: `Jobs`, `Events`, `EventType.client_visible`, `EventSubscriber`, the SSE hub's `types=` filter and per-event `Authz::check`. authorization: `Authz`, `AuthzTypeDef` for `core/*` types contributed by `CoreModule`, `list_subjects`, `dev.stube.core.share.created`. identity: accounts, memberships, invitations and its planned SSRF-safe egress client. mcp-host: `ToolSpec`, the parity harness.

Implementation order: this change follows the eight core changes. Groups that touch another change's code carry `Requires:` lines.

## Goals / Non-Goals

**Goals:**

- One guarded way to reach the internet, used by every module and core crate, so SSRF defence is written and tested once.
- A message path (in-app, Web Push, email) that is transactional with the data change that causes it, per-recipient, authorization-aware and removable (a removed member stops receiving anything).
- Operable on a home server: off until configured, no third-party account required for the default experience (in-app notifications work with no configuration).

**Non-Goals:** see proposal.md (mobile push beyond UnifiedPush, bounce handling, localization, other channels, outbound proxies, digests).

## Decisions

### D1. Placement, crates and SDK surface

| Crate           | `kind` | Owns                                                                                                                                                       | New dependencies                                                      |
| --------------- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| `stube-sdk`     | `sdk`  | `http_outbound`, `mail`, `notify` modules (traits, request and message types, `MailTemplate`, `NotificationKind`, `AccountContacts`, `Hosts::matches`), accessors, WIT | none (pure types; `Hosts::matches` is a small function)              |
| `stube-egress`  | `core` | `Egress` service, address policy, guarded resolver and connector, redirect and limit logic, `[http_outbound]`                                              | `hyper`, `hyper-util`, `hyper-rustls`, `rustls`, `webpki-roots`, `ipnet`, `idna` |
| `stube-mail`    | `core` | SMTP transport, template registry and renderer, outbox, `core.mail-send` job, admin routes, `[mail]`                                                       | `lettre` (tokio, rustls, no default features)                         |
| `stube-notify`  | `core` | notifications, preferences, push subscriptions, VAPID key, delivery jobs, derivation subscribers, routes, tools, `[notify]`                                | `p256`, `hkdf`, `aes-gcm`, `jsonwebtoken` (already used by identity)  |

All three crates contribute through `CoreModule` (core-foundation D3) and reach each other only through the SDK traits, registered with `ModuleCtxBuilder::service::<dyn T>(arc)`: `stube-notify` calls `Mail` and `HttpOutbound`; `stube-mail` and `stube-notify` read accounts through `AccountContacts`. No crate depends on another's tables.

**Why three crates, not one.** The services have different failure and trust properties (an operator-configured SMTP relay versus request-controlled URLs) and different owners of state (mail outbox, notification rows, no state for egress). One crate would also let mail code reach the egress internals. Each is small; none adds a dependency to the SDK.

**Contract version.** Additive: new modules, accessors, contribution kinds and trait methods take the next minor version of `MODULE_CONTRACT_VERSION` and the WIT package (core-foundation D2); whichever MVP change lands first takes 1.1.0, and modules that use `notify`, `mail` or `http_outbound` require the minor that contains these services. Nothing is removed or changed. `Capability::{Notify, Mail, HttpOutbound}` and `Hosts` already exist; this change defines what `Hosts` patterns mean (D2) and registers providers, so the startup rule "declared capability without provider fails" now passes for all three (`scratch` stays reserved).

**Reserved ids.** The problem namespaces `egress`, `mail` and `notify` are reserved module ids (core-foundation D3 reserved list, R26), so no module can mint `urn:stube:problem:mail:…` types. A future webmail module would use another id.

**Core callers.** A module's egress identity is its module id. Core crates identify as `core/<component>` (`core/identity`, `core/notify`) through `Egress::for_core(component)` in `stube-egress`; instance allow-lists name callers by these strings (D2).

### D2. `http_outbound`: the egress client

```rust
// stube_sdk::http_outbound
#[non_exhaustive]
pub struct OutboundRequest { pub method: Method, pub url: Url, pub headers: Vec<(HeaderName, String)>,
    pub body: Option<Bytes>, pub options: RequestOptions }
#[non_exhaustive]                                    // every field may only TIGHTEN the instance value
pub struct RequestOptions { pub timeout: Option<Duration>, pub max_response_bytes: Option<u64>,
    pub max_redirects: Option<u8>, pub ports: Option<Vec<u16>> }
#[non_exhaustive]
pub struct OutboundResponse { pub status: u16, pub headers: Vec<(String, String)>, pub body: Bytes,
    pub final_url: Url, pub redirects: u8 }
pub trait HttpOutbound: Send + Sync {
    fn send(&self, req: OutboundRequest) -> BoxFuture<'_, Result<OutboundResponse, EgressError>>;
}
#[non_exhaustive]
pub enum EgressError { DestinationNotAllowed(Reason), UpstreamFailed(Reason), UpstreamTimeout,
    ResponseTooLarge, TooManyRedirects, Busy }
```

**Taken by `calendar-ics-subscriptions` group 2.** The slice that Calendar needs is built first: the URL is text and `HttpOutbound` also has `check(url)`; `OutboundRequest` carries `url`, `accept` (a `Cow<'static, str>`, bounded and refusing control characters as `Reason::Header`), `timeout` and `max_response_bytes`, and `OutboundResponse` carries the final `host` from the last hop URL only (never a response header). The first client is `reqwest` with a checked resolver, system root certificates, no proxy variables and no cookies; a private answer on any hop is `Reason::Address` and never a fallback to an unchecked address. Production telemetry applies a global quiet-target cap to logs and exported spans (including `rustls` records bridged from `log`) so no transport destination, path, query or body is recorded even at trace or debug, and caps the MCP service's message records so whole tool answers are not repeated there either. It refuses the process's own interface networks as well as non-global ranges and the operator's `[http_outbound] deny` (which also adds `[identity] egress_deny`). It follows at most three redirects, each checked anew including cross-host, with no `Referer` or earlier address secrets, and bounds total time (10 s) and response size (5 MiB, lowered only by a request). What stays below: host patterns, methods and caller headers, request bodies, `private_allow`, `extra_ca_file`, `Busy`/concurrency, `Egress::for_core`, metrics, the established-peer recheck with a `hyper-util` connector, and the `From<EgressError> for Problem` mapping. The spec keeps every requirement.

`ctx.http_outbound()` returns `Err(CapabilityError::NotDeclared)` unless the manifest declares `HttpOutbound(_)`. The returned handle is bound to the module id, which is how the allowlist and the instance allow-list find the caller.

**Manifest allowlist (`Hosts`).** `Hosts::Allow(&[..])` lists host patterns: an exact host (`fcm.googleapis.com`) or `*.<suffix>` (`*.example.org`), which matches any subdomain at any depth and not the bare suffix. Matching is ASCII case-insensitive on the A-label (punycode) form of the host; the port is not part of a pattern. IP-literal hosts match no pattern, only `Hosts::Any`. `Hosts::Any` means any host that passes the address policy below; it does not mean any address. The registry validates patterns at startup (no scheme, path, port or interior wildcard; `*.` only as a prefix) and refuses `Allow(&[])`. The allowlist is enforced on the first request and on every redirect hop.

**Address policy.** After resolution (or for an IP-literal host) each address is classified. An address is allowed only when it is global unicast: not in IPv4 `0.0.0.0/8`, `10.0.0.0/8`, `100.64.0.0/10`, `127.0.0.0/8`, `169.254.0.0/16`, `172.16.0.0/12`, `192.0.0.0/24`, `192.0.2.0/24`, `192.88.99.0/24`, `192.168.0.0/16`, `198.18.0.0/15`, `198.51.100.0/24`, `203.0.113.0/24`, `224.0.0.0/4`, `240.0.0.0/4`; not in IPv6 `::/128`, `::1/128`, `64:ff9b::/96` and `64:ff9b:1::/48` (NAT64), `100::/64`, `2001::/23` (includes Teredo), `2001:db8::/32`, `2002::/16` (6to4), `fc00::/7`, `fe80::/10`, `fec0::/10`, `ff00::/8`; and IPv4-mapped (`::ffff:0:0/96`) or IPv4-compatible addresses are judged by their embedded IPv4 address. Everything outside `2000::/3` is refused. The list follows the IANA special-purpose registries (RFC 6890 and successors) and is one table in `stube-egress` with one test per row. The Calendar slice also refuses each address of the process's own interfaces, and for IPv6 its /64, plus `[http_outbound] deny` and `[identity] egress_deny`; `[http_outbound] deny` closes the gap when a container cannot see the home's public IPv6 prefix.

**Instance allow-list for private ranges.** Home servers legitimately call LAN services (a self-hosted push distributor, an internal OIDC provider). The operator names them:

```toml
[[http_outbound.private_allow]]
cidr = "192.168.1.0/24"
callers = ["core/notify", "core/identity"]   # required, non-empty: module ids or core/<component>
ports = [443, 8443]                          # optional; default: the global `ports`
```

A resolved or literal address inside a `cidr` is allowed for the listed callers only, on the listed ports. Loopback and link-local ranges are allowed only by an entry that contains them explicitly (`127.0.0.1/32`); there is no "allow all private" switch. Entries are read at startup; a malformed CIDR or an empty `callers` fails startup naming `http_outbound.private_allow[i]`.

**Resolution and DNS rebinding defence.**

1. The URL host is parsed once. A domain name is resolved exactly once per hop by the guarded resolver; its answers are classified and the disallowed ones dropped. No allowed address left → `DestinationNotAllowed`.
2. The connector connects only to addresses that resolver returned for that hop; the hostname is used for TLS SNI, certificate verification and the `Host` header, and is never resolved a second time. There is no time-of-check/time-of-use gap because the checked list is the connect list.
3. After the TCP connection is established and before any request byte is written, the connector compares the peer address with the checked list and with the policy. A mismatch (for example a transparent proxy or a resolver bypass) aborts with `DestinationNotAllowed`.
4. IP-literal hosts never reach the resolver; they are classified in step 1 directly. Decimal, octal, hexadecimal and shortened IPv4 literals are normalised by the URL parser before classification; hosts the parser reads as a domain are resolved normally.
5. Proxies are never used: the client ignores `HTTP_PROXY`/`HTTPS_PROXY`.

The client is built on `hyper-util`'s legacy client with a custom connector, not on `reqwest`, because `reqwest`'s connector does not expose the established peer address before the request is written (step 3). Identity's plan used `reqwest` with a filtering `Resolve`; the guard logic and its tests move over unchanged and gain steps 3 and 4.

**Scheme, port, credentials.** Allowed schemes come from `[http_outbound] schemes` (default `["https"]`); allowed ports from `ports` (default `[443]`); a request may pass `options.ports` to narrow further (identity's client-metadata fetch uses `[443]`). A URL with userinfo (`https://user:pass@host`) is refused: credentials do not belong in URLs and would leak into logs. A redirect from `https` to `http` is refused regardless of `schemes`.

**Redirects.** Followed manually, at most `min(max_redirects, options.max_redirects)` (default 3; identity passes 0). Each hop re-runs the full policy: scheme, port, manifest allowlist, resolution, address policy. `301`/`302`/`303` change `POST` to `GET` and drop the body; `307`/`308` keep method and body only when the body is buffered and small. `Authorization`, `Cookie` and `Proxy-Authorization` are dropped when the origin (scheme, host, port) changes. A redirect without a usable `Location` is a final response.

**Limits.** All are instance values that a request may only lower:

| Key                         | Default | Meaning                                                                                |
| --------------------------- | ------- | -------------------------------------------------------------------------------------- |
| `timeout`                   | `10s`   | whole call including redirects; `connect_timeout` (`5s`) applies per hop              |
| `max_response_bytes`        | `5 MiB` | checked against `Content-Length` first, then while streaming; excess aborts the read  |
| `max_request_bytes`         | `1 MiB` | request body                                                                           |
| `max_redirects`             | `3`     |                                                                                        |
| `max_concurrent_per_caller` | `16`    | a caller beyond it waits up to `timeout`, then gets `Busy`                              |

**Request hygiene.** No cookie jar and no `Set-Cookie` in responses; no automatic decompression (the client sends `Accept-Encoding: identity`, so there is no decompression bomb to cap); callers may not set `Host`, `Content-Length`, `Transfer-Encoding`, `Connection`, `Proxy-*` or `Upgrade`; the default `User-Agent` is `Stube/<version>` and does not include the instance URL. HTTP/1.1 and HTTP/2 over TLS with certificate verification against `webpki-roots` plus an optional `[http_outbound] extra_ca_file` (for a LAN service behind a private CA); verification cannot be turned off.

**Observability.** One span per call with `http.request.method`, `server.address`, `server.port`, `url.scheme`, `http.response.status_code` and the caller; never the path or query, which may carry secrets (core-foundation D13's rule extended). Metrics: `stube_egress_requests_total{caller,outcome}`, `stube_egress_request_duration_seconds{caller}`, `stube_egress_blocked_total{reason}` with `reason` in `scheme`, `port`, `host`, `address`, `userinfo`, `redirect`, `header`.

**Error mapping.** `EgressError` converts to `Problem` as in the table under "Problem types". Callers that surface a fetch failure to a user (identity's client-metadata fetch) map it to their own protocol error and must not echo the resolved address.

**Not covered.** A caller can still be tricked into fetching a *public* URL it did not intend; the allowlist, port and size limits bound that, and callers with user-supplied URLs are expected to pin options (Web Push does, D6). Response bodies are untrusted input.

### D3. `mail`: SMTP submission, templates, outbox

```rust
// stube_sdk::mail
#[non_exhaustive] pub struct NewMail { pub template: String, pub to: Recipient,
    pub variables: BTreeMap<String, String>, pub dedup_key: Option<String> }
pub struct Recipient { pub address: String, pub name: Option<String> }   // exactly one recipient per mail
#[non_exhaustive] pub struct MailTemplate { pub id: String /* "<module>.<name>" */, pub subject: String,
    pub text: String, pub html: String, pub variables: Vec<TemplateVar> }        // Contribution, key = id
pub struct TemplateVar { pub name: String, pub kind: VarKind /* Text | Url */ }
pub enum MailError { NotConfigured, RateLimited { retry_after: Option<Duration> }, UnknownTemplate,
    InvalidRecipient, InvalidVariables(String), TooLarge }
pub trait Mail: Send + Sync {
    fn is_configured(&self) -> bool;
    fn enqueue<'a>(&'a self, tx: &'a mut HouseholdTx, mail: NewMail) -> BoxFuture<'a, Result<MailId, MailError>>;
}
```

`ctx.mail()` needs the `mail` capability. `enqueue` is transactional (a transactional outbox): the message exists only if the caller's transaction commits, which is what makes "create invitation and send its email" atomic.

**Transport.** SMTP submission (RFC 6409) to an operator-configured relay: `security = "starttls"` (default, port 587, RFC 3207, STARTTLS required: a relay that does not offer it fails the delivery, there is no downgrade), `"tls"` (implicit TLS, port 465, RFC 8314) or `"none"` (only for loopback hosts, or when `allow_plaintext = true`, for local test sinks). `AUTH PLAIN`/`LOGIN` (RFC 4954) is attempted only on an encrypted channel. Certificates are verified against `webpki-roots` plus the optional `[mail] ca_file` (separate from `[http_outbound] extra_ca_file`, so trusting a private CA for one does not widen the other). The SMTP destination is operator-configured, not request-controlled, so it does not go through `http_outbound`; nothing a user supplies selects a host or port. The MVP assumes an authenticated submission relay that handles DKIM and SPF for the sender domain; it is bounce-free: the envelope sender is `[mail] from`, a rejected message is recorded as failed and not retried, and DSNs land in that mailbox for a human.

**Message format.** Built with `lettre`'s message builder: RFC 5322 headers `From` (fixed to `[mail] from`), one `To`, `Subject` (RFC 2047 encoded when non-ASCII), `Date`, `Message-ID` (`<uuidv7@<host of server.public_url>>`), `MIME-Version`, `Auto-Submitted: auto-generated` (RFC 3834) and `multipart/alternative` (RFC 2046) with a `text/plain; charset=utf-8` part first and a `text/html; charset=utf-8` part second, `quoted-printable` or `base64` per `lettre`. Addresses must be ASCII local parts with an IDNA (punycode) domain; SMTPUTF8 (RFC 6531) is refused as `InvalidRecipient`. Header values are built through the builder; template variables never reach a header except `Subject`, where CR and LF are replaced by spaces and the rendered result is capped at 150 characters.

**Templates.** A `MailTemplate` is data, so it maps to WIT and needs no template engine in the SDK. Placeholders are `{{name}}` and must be declared in `variables`; undeclared placeholders, declared-but-unused variables and subjects with line breaks fail startup validation. Rendering: `text` and `subject` receive the raw value; `html` receives the value HTML-escaped (`& < > " '`). A `Url` variable must parse as an `http` or `https` URL without userinfo, at most 2048 characters; in HTML a placeholder may appear inside a tag only if its variable is `Url` (so a text value can never become `href="javascript:…"`). The core wraps the `html` fragment in one fixed layout (instance name, footer with the notification settings link); the `text` part is sent as rendered. Missing or extra variables at `enqueue` return `InvalidVariables`. Core templates: `core.invitation` (`household_name`, `inviter_name`, `invite_url`, `expires_at`), `core.notification` (`title`, `body`, `open_url`, `settings_url`), `core.test` (`instance_name`). Text is English only (proposal non-goals).

**Outbox (schema `core`, owned by `stube-mail`).**

```sql
CREATE TABLE core.mail_outbox (
  household_id   uuid NOT NULL, id uuid NOT NULL,                       -- UUIDv7
  template       text NOT NULL,
  sealed         bytea,                                                 -- recipient + variables, sealed; NULL once finished
  recipient_hash bytea NOT NULL,                                        -- Sealer::derive('stube/mail/recipient/v1').mac(lowercased address)
  status         text NOT NULL CHECK (status IN ('queued','sent','failed')),
  attempts       integer NOT NULL DEFAULT 0,
  error_code     text CHECK (error_code ~ '^[a-z][a-z0-9-]{0,63}$'),
  dedup_key      text,
  created_at     timestamptz NOT NULL DEFAULT now(),
  finished_at    timestamptz,
  PRIMARY KEY (household_id, id));
CREATE UNIQUE INDEX mail_outbox_dedup  ON core.mail_outbox (household_id, template, dedup_key) WHERE dedup_key IS NOT NULL;
CREATE INDEX        mail_outbox_window ON core.mail_outbox (household_id, created_at);
CREATE INDEX        mail_outbox_rcpt   ON core.mail_outbox (household_id, recipient_hash, created_at);
SELECT core.enable_tenant_isolation('core.mail_outbox');
SELECT core.enable_instance_scope('core.mail_outbox', ARRAY['SELECT','DELETE']);   -- household purge
```

The `sealed` column holds the recipient address and the variables (which can contain a one-time invitation URL) sealed with `Sealer::derive("stube/mail/outbox/v1", household ‖ id)`, so a database dump alone discloses neither. When the message is sent, or fails permanently, `sealed` is set to `NULL` in the same transaction that records the status; rows are deleted `[mail] outbox_retention_days` (default 7) after `finished_at` by a per-household recurring job. `recipient_hash` lets rate limits and the admin overview count without keeping addresses.

**Rate limits** (checked in `enqueue`, in the caller's transaction): `[mail] household_per_hour` (default 100) and `recipient_per_day` (default 5, per household and recipient hash). Over a limit, `enqueue` returns `RateLimited { retry_after }` and writes nothing. Best-effort senders (the notification email channel) treat that as "skip"; explicit user actions (an invitation) surface it as 429 `rate-limited` with `Retry-After`. Delivery is paced in-process by `[mail] send_per_minute` (default 60) so a burst never exceeds the relay's limit; pacing delays, it does not drop. Counts are read with plain `count(*)` queries, so two concurrent enqueues can both pass a limit by a small margin; the limits are abuse brakes, not quotas.

**Delivery.** Job kind `core.mail-send` (queue `mail`, priority 0, lease 60 s, `max_attempts` 6) enqueued with `dedup_key = mail:<id>` in the same transaction as the outbox row. The handler opens the sealed content, renders, submits, and records the result in one `HouseholdTx` (fenced with `JobCtx::complete_in`). Classification: SMTP `2xx` → `sent`; `4xx`, connection, timeout and TLS-handshake errors → `JobOutcome::Retry` with the job backoff; `5xx` and `AUTH` failure → `Permanent { code }` with `error_code` in {`smtp-rejected`, `smtp-auth-failed`, `recipient-rejected`}; exhausting attempts → `failed` with `retries-exhausted`. A rendering failure (should not happen after enqueue validation) is `Permanent { template-error }`. A message for a household that was deleted is cancelled by the job system.

**Unconfigured instance.** With `[mail] host` unset the provider still registers (so modules declaring `mail` start): `is_configured()` is `false` and `enqueue` returns `NotConfigured`, mapped to 503 `urn:stube:problem:mail:not-configured`. Modules branch on `is_configured()` to hide email options.

**Admin surface (REST only).** `GET /api/v1/admin/mail` (instance admin) returns `{configured, host, port, security, from, counts: {queued, sent, failed} for the last 24 h, last_error_code}` with no credentials. `POST /api/v1/admin/mail/test` (instance admin, step-up) sends `core.test` synchronously to the caller's own verified address (never to a body-supplied address, so it cannot be used to relay) and answers `{status: "sent"}`; a failure answers 502 `urn:stube:problem:mail:delivery-failed` with `reason` in {`connect`, `tls`, `auth`, `rejected`, `timeout`}. It bypasses the outbox (an instance action has no household) and counts against `send_per_minute`.

### D4. `notify`: notifications, kinds and the send path

```rust
// stube_sdk::notify
#[non_exhaustive] pub struct NotificationKind {      // Contribution, key = kind
    pub kind: String,            // "<module>.<name>", prefix = contributing module id; "core.*" from CoreModule only
    pub category: String,        // preference category, [a-z][a-z0-9-]*
    pub category_title: String,  // shown in preferences; all kinds of one category must agree
    pub default_channels: Channels,   // { in_app, push, email }; all kinds of one category must agree
    pub urgency: Urgency,        // VeryLow | Low | Normal | High  (RFC 8030 Urgency)
    pub ttl: Duration,           // push TTL (RFC 8030), 1 minute to 28 days
}
#[non_exhaustive] pub struct NewNotification { pub recipient: AccountId, pub kind: String,
    pub title: String /* ≤ 120 chars */, pub body: String /* ≤ 500 chars */,
    pub subject: Option<GlobalId>, pub actor: Option<AccountId>, pub dedup_key: Option<String> }
pub enum SendOutcome { Stored(NotificationId), Deduplicated(NotificationId), Suppressed }
pub enum NotifyError { UnknownKind, Invalid(String), RecipientNotMember, ModuleDisabled }
pub trait Notify: Send + Sync {
    fn send<'a>(&'a self, tx: &'a mut HouseholdTx, n: NewNotification) -> BoxFuture<'a, Result<SendOutcome, NotifyError>>;
}
pub trait AccountContacts: Send + Sync {     // implemented by stube-identity (D12)
    fn contact<'a>(&'a self, account: AccountId) -> BoxFuture<'a, Result<Option<Contact>, Problem>>;
}
pub struct Contact { pub display_name: String, pub verified_email: Option<String> }
```

`ctx.notify()` is bound to the calling module (like `ctx.events()`), needs the `notify` capability, and refuses kinds whose prefix is not the module id. Titles and bodies are plain text; clients render them as text, never as HTML or Markdown. Producers are trusted first-party or SDK code that has already decided the recipient may know the text: `send` verifies membership, not object visibility (the live `subject` summary in listings is authorization-filtered, D5).

**`send` steps (one `HouseholdTx`):**

1. Validate kind, lengths, `dedup_key` (≤ 128 chars) and that the module is enabled for the household (`ModuleDisabled`).
2. Verify the recipient is a member of the household: `core.memberships` is tenant-visible, so this is one `SELECT` in the caller's transaction. Otherwise `RecipientNotMember`.
3. Resolve effective channels (D7). If none is on, return `Suppressed` and write nothing.
4. `INSERT … ON CONFLICT (household_id, account_id, kind, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING RETURNING id`; on conflict return `Deduplicated(existing)` with no further effect. A `dedup_key` therefore means "at most one notification per recipient and kind while the row is retained".
5. If `in_app`: write the recipient tuple (`core/notification:<id>#recipient@account`, expiring at `created_at + retention`) through `Authz::write`, and publish `dev.stube.core.notification.created` (D5).
6. If `push` or `email`: enqueue job `core.notify-deliver` (dedup `deliver:<id>`).

**Schema (schema `core`, owned by `stube-notify`).**

```sql
CREATE TABLE core.notifications (
  household_id uuid NOT NULL, id uuid NOT NULL,                  -- UUIDv7; global id stube:core:notification:<id>
  account_id   uuid NOT NULL,
  kind text NOT NULL, category text NOT NULL,
  title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120),
  body  text NOT NULL CHECK (char_length(body) <= 500),
  subject text, actor uuid, dedup_key text,
  in_app boolean NOT NULL, push boolean NOT NULL, email boolean NOT NULL,   -- channels decided at send time
  created_at timestamptz NOT NULL DEFAULT now(), read_at timestamptz,
  PRIMARY KEY (household_id, id));
CREATE UNIQUE INDEX notifications_dedup  ON core.notifications (household_id, account_id, kind, dedup_key) WHERE dedup_key IS NOT NULL;
CREATE INDEX        notifications_inbox  ON core.notifications (household_id, account_id, id DESC) WHERE in_app;
CREATE INDEX        notifications_unread ON core.notifications (household_id, account_id) WHERE in_app AND read_at IS NULL;
CREATE INDEX        notifications_subject ON core.notifications (household_id, subject) WHERE subject IS NOT NULL;
SELECT core.enable_tenant_isolation('core.notifications');
SELECT core.enable_instance_scope('core.notifications', ARRAY['SELECT','DELETE']);    -- household purge subscriber

CREATE TABLE core.notification_preferences (
  household_id uuid NOT NULL, account_id uuid NOT NULL,
  prefs jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, account_id));
SELECT core.enable_tenant_isolation('core.notification_preferences');
SELECT core.enable_instance_scope('core.notification_preferences', ARRAY['SELECT','DELETE']);

CREATE TABLE core.push_subscriptions (
  household_id uuid NOT NULL, id uuid NOT NULL, account_id uuid NOT NULL,
  endpoint_hash bytea NOT NULL,                                  -- sha-256 of the endpoint URL
  sealed bytea NOT NULL,                                         -- endpoint, p256dh, auth sealed (D6)
  endpoint_host text NOT NULL, label text,
  created_at timestamptz NOT NULL DEFAULT now(), expires_at timestamptz,
  last_success_at timestamptz, failures integer NOT NULL DEFAULT 0,
  PRIMARY KEY (household_id, id),
  UNIQUE (household_id, account_id, endpoint_hash));
SELECT core.enable_tenant_isolation('core.push_subscriptions');
SELECT core.enable_instance_scope('core.push_subscriptions', ARRAY['SELECT','DELETE']);

CREATE TABLE core.push_vapid (                                    -- one row: the instance's VAPID key pair
  id smallint PRIMARY KEY CHECK (id = 1), public_key bytea NOT NULL, private_sealed bytea NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now());
SELECT core.enable_instance_scope('core.push_vapid', ARRAY['SELECT','INSERT']);
```

Notifications are per (household, account) because accounts are instance-wide and every tenant row carries `household_id` under RLS. A member of two households has two independent inboxes, and the web shell shows the active household's. `core.push_vapid` has no `household_id`; it is an instance-scope table like `core.sealing_keys` (core-foundation D10) and is read in an `InstanceTx`.

**Delivery job `core.notify-deliver`** (queue `notify`, household job). It re-reads the row; if the account is no longer a member it finishes without sending. Then:

- **push:** if the account already has `[notify] push_per_hour` (default 20) push-enabled notifications in the last hour, skip pushing (the in-app row remains); otherwise enqueue one `core.push-send` job per subscription (dedup `<notification id>:<subscription id>`), so a failing endpoint retries alone (D6).
- **email:** `AccountContacts::contact(account)`; with a verified email, `Mail::enqueue` template `core.notification` (`title`, `body`, `open_url`, `settings_url`; `dedup_key = notification id`). `NotConfigured`, `RateLimited` and an absent or unverified address skip the channel and count `stube_notify_skipped_total{channel,reason}`.

`open_url` is `<public_url>/?open=<url-encoded subject global id>` when the notification has a subject and `<public_url>/?notifications=<notification global id>` otherwise. The server does not resolve the subject for push or email: the shell resolves `?open=` through `POST /api/v1/objects/resolve` as the signed-in person, so authorization is applied where the person is authenticated (Cross-change needs).

**Retention.** Recurring per-household job `core.notify-prune` (daily) deletes notifications older than `[notify] retention_days` (default 90, minimum 7) in batches of 1,000; the authorization tuple has the same expiry and is removed by authorization's own prune.

### D5. Listing, read state, rendering and the event stream

- `GET /api/v1/notifications` lists the caller's own `in_app` rows newest first (`id DESC`), with sealed keyset cursors from the gateway helper bound to principal, household and filter. Each item carries `id`, `kind`, `category`, `title`, `body`, `created_at`, `read_at`, `subject` and `actor`. `subject` is rendered through core-foundation's object-resolution service function with `Authz::check_batch(principal, "view", …)`; a subject the caller cannot view, that no longer exists, or whose module is off for the household renders as `null`, and the stored text is returned unchanged (the person was already shown it). `actor` is `{id, name}` with `name` omitted once the account left the household (the activity-feed rule). The response also carries `unread_count`.
- `POST /api/v1/notifications/read` takes exactly one of `ids` (≤ 100), `before` (a notification id: everything up to and including it) or `all: true`, and returns `{updated, unread_count}`. Ids that are not the caller's rows are skipped, so the call reveals nothing about other accounts' ids (`updated` counts changed rows only). It publishes one `dev.stube.core.notification.read` event when `updated > 0`.
- `DELETE /api/v1/notifications/{id}` removes the caller's row (404 for anyone else's) and its tuple, and publishes `dev.stube.core.notification.dismissed`.
- Access is own-rows-only in SQL (`account_id = principal.account_id`) on top of RLS. A principal without an account (share link) gets 403 `forbidden`; a token without a household gets 403 `household-required`.

**Event stream.** The producer transaction publishes client-visible events through `Events::publish`; the existing SSE hub (`GET /api/v1/events?types=dev.stube.core.notification.*`) delivers them. Event types are declared with `client_visible: true` and `read_permission: "view"` on the notification:

| Type                                  | Subject                              | Data                                          |
| ------------------------------------- | ------------------------------------ | --------------------------------------------- |
| `dev.stube.core.notification.created` | `stube:core:notification:<id>`       | `{kind, category, created_at}`                |
| `dev.stube.core.notification.read`    | first changed notification           | `{ids: [≤100 changed ids], unread_count}`     |
| `dev.stube.core.notification.dismissed` | the dismissed notification          | `{unread_count}`                              |

Titles and bodies never enter event data; the client fetches `GET /api/v1/notifications/{id}`. Per-recipient delivery comes from the hub's per-event check: `core/notification` is an authorization type contributed by `CoreModule` (`recipient: [account]`, `view = recipient`), the same pattern as `core/export` in core-foundation D17, so another member's stream fails the `view` check and drops the event. For `read` the subject is the first changed row; every row in one call belongs to one account, so one check stands for all. A `read` or `dismissed` event whose subject row is already pruned is dropped silently, which clients tolerate because they refetch on reconnect and on `reset`.

### D6. Web Push (RFC 8030, RFC 8291, RFC 8292)

**Opt-in.** `[notify.web_push] enabled = false` by default. Browser push services (Google, Mozilla, Apple, Microsoft) learn that a push happened, when, and roughly its size, so an operator opts in knowingly. With it on, `contact` (a `mailto:` or `https:` URI) is required: it becomes the VAPID `sub` claim, which push services use to reach an operator.

**VAPID key pair.** At first start with web push enabled, generate an ECDSA P-256 key pair; store the public key and the private key sealed (`Sealer::seal("stube/webpush/vapid/v1", b"", …)`) in `core.push_vapid`. The key is never rotated automatically (a new key invalidates every subscription, which is bound to the application server key); deleting the row and restarting rotates it and subscribers must re-register. The public key (uncompressed point, base64url) is published in discovery:

```json
"notifications": { "href": "/api/v1/notifications",
                   "web_push": { "vapid_public_key": "BEl62i…", "payload_max_bytes": 2048 } }
```

`web_push` is absent when disabled, so clients detect support from discovery.

**Subscription registration.** `POST /api/v1/notifications/push/subscriptions` takes the W3C `PushSubscription` JSON (`endpoint`, optional `expirationTime`, `keys: {p256dh, auth}`) plus an optional `label` (≤ 64 chars). Validation (each failure is `validation` with a JSON Pointer): `endpoint` is an absolute `https` URL of at most 2048 characters without userinfo, on port 443 (or a port allowed by a `private_allow` entry); its host matches `[notify.web_push] allowed_endpoint_hosts`; `p256dh` is a valid uncompressed P-256 point (65 bytes, first byte `0x04`, on the curve); `auth` is 16 bytes. The default `allowed_endpoint_hosts` are the browser vendors' push services: `fcm.googleapis.com`, `*.push.services.mozilla.com`, `*.push.apple.com`, `*.notify.windows.com`; a self-hosted UnifiedPush distributor is added by the operator (D8). The allowlist is the first SSRF barrier (a user cannot make the server POST to an arbitrary public host); the egress guard is the second (a listed host that resolves to a private address is still refused). A person has at most `[notify.web_push] max_subscriptions_per_account` (default 10) subscriptions per household; the 11th is 409 `urn:stube:problem:notify:subscription-limit`. A repeated registration of the same endpoint updates keys and label in place and answers 200 (201 on first creation), which also makes client retries safe. Endpoint, keys and `auth` are stored sealed with `Sealer::derive("stube/webpush/subscription/v1", household ‖ account ‖ id)`; the row keeps only `endpoint_hash` and `endpoint_host` in clear, and the API never returns keys or the endpoint path (only `endpoint_host`).

**Encryption (RFC 8291 with RFC 8188 `aes128gcm`).** For each message: a fresh ECDH P-256 key pair and a 16-byte random salt; `ecdh_secret` with the subscription's `p256dh`; `key_info = "WebPush: info" ‖ 0x00 ‖ ua_public ‖ as_public`; `IKM = HKDF-SHA256(salt = auth, ikm = ecdh_secret, info = key_info, 32)`; then `CEK` (16 bytes, info `"Content-Encoding: aes128gcm" ‖ 0x00`) and `NONCE` (12 bytes, info `"Content-Encoding: nonce" ‖ 0x00`) from `HKDF-SHA256(salt, IKM)`; a single record with delimiter `0x02`, record size 4096, header `salt ‖ rs ‖ idlen ‖ as_public`. The implementation is checked against the RFC 8291 appendix test vector. The plaintext is capped at `payload_max_bytes` (2048), below the 3993-byte ceiling every push service must accept.

**Payload.** JSON `{"id": "<notification global id>", "kind", "title", "body", "url", "ts"}`. With the preference `push_preview = false`, `title` is the fixed string `New notification` and `body` is empty. `url` is the `open_url` of D4, relative to the origin that registered the subscription; the service worker (client-architecture) opens it on click.

**Delivery job `core.push-send`** (queue `notify`, `max_attempts` 6). Open the sealed subscription; check `endpoint_host` against the current allowlist (a host removed from the list since registration deletes the subscription); sign a VAPID JWT (ES256, claims `aud` = endpoint origin, `exp` = now + 12 h, `sub` = contact; cached per audience for 6 h) and send through `HttpOutbound` with caller `core/notify`, `options { max_redirects: 0, max_response_bytes: 16 KiB, timeout: 10 s, ports: [443] }`, headers `Authorization: vapid t=<jwt>, k=<public key>`, `Content-Encoding: aes128gcm`, `TTL: <kind ttl seconds>`, `Urgency: <kind urgency>` and `Content-Type: application/octet-stream`. Responses:

| Push service answer                        | Action                                                                                  |
| ------------------------------------------ | --------------------------------------------------------------------------------------- |
| `201`                                      | `Done`; `last_success_at = now`, `failures = 0`                                         |
| `404`, `410`                               | the subscription is gone: delete it; `Done`                                             |
| `413`                                      | payload too large: `Permanent { code: payload-too-large }`                              |
| `400`, `401`, `403`                        | `failures += 1`; `Permanent { code: push-rejected }`; delete after 5 consecutive         |
| `429`, `5xx`, egress timeout or failure    | `Retry { after: Retry-After if present }`                                               |
| egress `DestinationNotAllowed`             | delete the subscription; `Permanent { code: destination-not-allowed }`                  |

A subscription past its `expirationTime` is deleted by the delivery job instead of being sent to.

### D7. Preferences

A preference is per (household, account) because settings in core-foundation D16 are. Resolved shape and storage:

```json
{ "push_preview": true,
  "categories": [ { "id": "sharing", "title": "Sharing",
                    "channels": { "in_app": true, "push": true, "email": true }, "source": "default" } ] }
```

The row `prefs` holds overrides only: `{"push_preview": false, "categories": {"sharing": {"email": false}}}`. `PATCH` is an RFC 7396 merge patch over it (`null` removes an override and restores the default). Categories listed are those of kinds contributed by `core` and by modules enabled for the household; an unknown category or channel is `validation` with a pointer (`/categories/foo`). **Effective channel** = override, else the category default; then masked by availability at delivery: `push` needs web push enabled and a subscription, `email` needs `Mail::is_configured()` and a verified address. Core kinds and defaults:

| Kind                      | Category    | Defaults (in-app / push / email) | Source                                          |
| ------------------------- | ----------- | -------------------------------- | ----------------------------------------------- |
| `files.folder-shared` (sent by Files, D13) | `sharing` | on / on / on | `dev.stube.core.share.created`                |
| `core.member-joined`      | `household` | on / off / off                   | `dev.stube.core.membership.created`             |

**One setting per category.** A person has exactly one setting per channel per category, whichever module's kind produced the notification: kinds of one category share its title and defaults (startup refuses disagreement, D4), so there is one email switch for `sharing`, not one per module. A "shared with you" notice is its module's own kind in `sharing` (D13 names the first two, for albums and Files folders); the core derives none, so one share never gives two notices.

`push_preview` defaults to `true` (the notification reaches only the registered device); people who do not want content on a lock screen turn it off. Email defaults to on for sharing because a family member who rarely opens the web desktop otherwise never sees a share; it is rate limited (D3) and one switch away from off.

### D8. Mobile push decision

**Decision.** Mobile push is out of the MVP, with one exception that costs no server code: UnifiedPush.

- FCM and APNs are not supported. They require an app registered with Google or Apple, credentials held by the app's publisher, and a third-party sender; a self-hosted instance running a published Photos or General app has none of those, and shipping per-instance builds is not acceptable.
- UnifiedPush distributors (ntfy, Gotify with the UnifiedPush plugin, others) expose a push endpoint URL, and UnifiedPush 2 clients register it with the application server's VAPID public key and receive RFC 8291 key material, so the application server sends standard Web Push messages. The sender in D6 is therefore already a UnifiedPush sender: the mobile app registers through `POST /api/v1/notifications/push/subscriptions` like a browser, once the operator adds the distributor's host to `allowed_endpoint_hosts` (and to `private_allow` if it sits on the LAN).
- What the MVP does not include is the Flutter side: registering with a distributor, receiving the message and showing it. mobile-apps may add it; until then the mobile apps show in-app notifications while open. The server needs no change when they do.

### D9. WIT mapping

The three services map to WIT interfaces in the same style as the other service changes (host imports; plain records; `household-tx` as a borrowed resource):

```wit
interface http-outbound {
  record request { method: string, url: string, headers: list<tuple<string, string>>, body: option<list<u8>>,
                   timeout-ms: option<u32>, max-response-bytes: option<u64>, max-redirects: option<u8>, ports: option<list<u16>> }
  record response { status: u16, headers: list<tuple<string, string>>, body: list<u8>, final-url: string, redirects: u8 }
  variant egress-error { destination-not-allowed(string), upstream-failed(string), upstream-timeout,
                         response-too-large, too-many-redirects, busy }
  send: func(req: request) -> result<response, egress-error>;
}
interface mail {
  use types.{household-tx};
  record new-mail { template: string, to: string, to-name: option<string>,
                    variables: list<tuple<string, string>>, dedup-key: option<string> }
  variant mail-error { not-configured, rate-limited(option<u32>), unknown-template, invalid-recipient,
                       invalid-variables(string), too-large }
  is-configured: func() -> bool;
  enqueue: func(tx: borrow<household-tx>, mail: new-mail) -> result<string, mail-error>;
}
interface notify {
  use types.{household-tx};
  record new-notification { recipient: string, kind: string, title: string, body: string,
                            subject: option<string>, actor: option<string>, dedup-key: option<string> }
  variant send-outcome { stored(string), deduplicated(string), suppressed }
  variant notify-error { unknown-kind, invalid(string), recipient-not-member, module-disabled }
  send: func(tx: borrow<household-tx>, n: new-notification) -> result<send-outcome, notify-error>;
}
```

`mail-template` and `notification-kind` are `contribution` records with `payload-json` (core-foundation D18: new kinds need no WIT change). The guest never sees addresses it did not supply, never opens a socket, and cannot choose a caller identity: the host binds the module id. `AccountContacts` is host-only.

### D10. Events, jobs and owned objects

- **Schema owned:** `core.notifications`, `core.notification_preferences`, `core.push_subscriptions`, `core.push_vapid` (`stube-notify`, migration source `core/notify`); `core.mail_outbox` (`stube-mail`, source `core/mail`). `stube-egress` owns no tables.
- **Emits:** `dev.stube.core.notification.created|read|dismissed` (client-visible, D5). No other event: mail and push outcomes are metrics, not events.
- **Consumes** (all `Household` scope except the purge which runs in an `InstanceTx` and only deletes):
  - `dev.stube.core.share.created` → the module's own subscriber (D13); `dev.stube.core.membership.created` → `core.notify-member-joined`.
  - `dev.stube.core.membership.removed` → `core.notify-member-removed`: delete that account's notifications, preferences and push subscriptions in that household and `Authz::remove_object` their tuples, so a removed member receives nothing more.
  - `dev.stube.core.household.deleted` → `core.notify-household-purge` and `core.mail-household-purge` (instance scope; enqueue deduplicated batch jobs, as in search-and-activity D9).
  - `dev.stube.core.module.purged` → `core.notify-module-purge`: delete notifications whose kind has that module's prefix.
  - `dev.stube.*.*.deleted` → `core.notify-subject-deleted`: delete notifications whose `subject` is the deleted object.
- **Job kinds:** `core.notify-deliver`, `core.push-send`, `core.notify-prune` (recurring), `core.notify-household-purge`, `core.notify-module-purge`, `core.mail-send`, `core.mail-prune` (recurring), `core.mail-household-purge`. Queues `notify` and `mail` use the generic queue defaults of jobs-and-events.
- **Derivation details.** A module's "shared with you" kind derives from `dev.stube.core.share.created` as D13 describes for folders. `core.notify-member-joined`: recipients are `Authz::list_subjects(core/household:<id>, "manage")` minus the new member; title uses the new member's display name and the household name; `dedup_key` is the event id.
- **Metrics:** `stube_notify_sent_total{kind,outcome}`, `stube_notify_skipped_total{channel,reason}`, `stube_push_deliveries_total{result}`, `stube_mail_deliveries_total{result}`, `stube_mail_outbox_depth`.

### D11. REST and MCP surface, authorization and idempotency

| Route / tool                                                                | `RouteMeta`                                         | Authorization                                                                    |
| --------------------------------------------------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------------- |
| `GET /api/v1/notifications`, tool `core_list_notifications`                 | read                                                | own rows; subject summaries authz-filtered                                       |
| `GET /api/v1/notifications/{id}`                                            | read                                                | own row, else 404                                                                |
| `POST /api/v1/notifications/read`, tool `core_mark_notifications_read`      | write, idempotency `Replay`                         | own rows only                                                                    |
| `DELETE /api/v1/notifications/{id}`                                         | write, idempotency `Replay`                         | own row, else 404                                                                |
| `GET /api/v1/notifications/preferences`, `core_get_notification_preferences`| read                                                | own preferences                                                                  |
| `PATCH /api/v1/notifications/preferences`, `core_update_notification_preferences` | write, idempotency `Replay`                    | own preferences                                                                  |
| `GET /api/v1/notifications/push/subscriptions`                              | read                                                | own subscriptions                                                                |
| `POST /api/v1/notifications/push/subscriptions`                             | write, idempotency `Replay`                         | own account                                                                      |
| `DELETE /api/v1/notifications/push/subscriptions/{id}`                      | write, idempotency `Replay`                         | own subscription, else 404                                                       |
| `GET /api/v1/admin/mail`                                                    | read, `extra_scopes: [instance:admin]`              | instance admin                                                                   |
| `POST /api/v1/admin/mail/test`                                              | write, `extra_scopes: [instance:admin]`, `Replay`   | instance admin, step-up (`auth_time` ≤ 10 min)                                   |

Scopes are `core:read` and `core:write` by method; `Link` principals have no account and get 403 `forbidden`; tokens without a household get 403 `household-required` on every household route. The four tools are `ToolSpec` contributions of the `core` pseudo-module with `ParityCase`s against the REST routes; `core_list_notifications` output is `UserControlled` (titles name user content), the preference tools are `Trusted`. REST-only, by decision: dismissal (a UI gesture; mark-read covers agent triage), push subscriptions (browser-bound device secrets that an agent cannot hold, and listing them discloses devices), and the mail admin routes (operator surface; `instance:admin` is never granted to MCP clients, the same exemption jobs-and-events uses). All of them are declared as `ParityExemption`s with these reasons.

### D12. Configuration

```toml
[http_outbound]                  # registered by stube-egress
schemes = ["https"]
ports = [443]
timeout = "10s"
connect_timeout = "5s"
max_response_bytes = "5MiB"
max_request_bytes = "1MiB"
max_redirects = 3
max_concurrent_per_caller = 16
extra_ca_file = "/etc/stube/lan-ca.pem"      # optional
[[http_outbound.private_allow]]
cidr = "192.168.1.0/24"
callers = ["core/notify"]

[mail]                           # registered by stube-mail; unset host = not configured
host = "smtp.example.org"
port = 587                       # default 587 (starttls) or 465 (tls)
security = "starttls"            # starttls | tls | none
username = "stube"
password = "…"                   # secret, _FILE supported
from = "Stube <stube@example.org>"
helo_name = "stube.example.org"  # default: host of server.public_url
ca_file = "/etc/stube/relay-ca.pem"
allow_plaintext = false
household_per_hour = 100
recipient_per_day = 5
send_per_minute = 60
outbox_retention_days = 7

[notify]                         # registered by stube-notify
retention_days = 90              # >= 7
push_per_hour = 20
[notify.web_push]
enabled = false
contact = "mailto:admin@example.org"
allowed_endpoint_hosts = ["fcm.googleapis.com", "*.push.services.mozilla.com", "*.push.apple.com", "*.notify.windows.com"]
max_subscriptions_per_account = 10
```

Unknown keys fail startup. `mail.password` is a registered secret key (core-foundation D9). `private_allow` is TOML-file only (arrays of tables are not expressible in `STUBE_*` variables). Validation errors name the key (`mail.security`, `notify.web_push.contact`).

### D13. Slice 1: one kind, the inbox and the web list

Where D1 to D12 and this section differ, this section holds until a later slice needs more.

**In.** The `notify` part of the SDK contract, `stube-notify` with the notification and preference tables, `Notify::send`, list, mark read, dismiss, preferences, the MCP tool `core_list_notifications`, retention and lifecycle, the web list behind the bell, and the Photos album notices (`photos-album-notices`). Then, as a second sender, the Files folder notice.

**Why core.** Two modules send: Photos (new photos in a shared album) and Files (a folder was shared with you). The inbox, the switches, the access check and the lifecycle are written once.

**No type without a user.** `NotificationKind` has `kind`, `category`, `category_title` and `default_channels`; `Channels` has `in_app` only. There is no `urgency`, `ttl`, `Contact`, `AccountContacts` or mail type, and `mail` stays unprovided here. Fields arrive with the slice that reads them, which is additive. Preferences list `in_app` only and have no `push_preview`. Retention is 90 days, fixed. `calendar-ics-subscriptions` group 2 adds the GET-only `http_outbound` slice (request/response/error types with host, `check`, `send` and `[http_outbound] deny`) and registers its provider in the server and worker.

**Table.** `core.notifications` has no `in_app`, `push` or `email` column while the inbox is the only channel: a row exists only if the recipient wants it there.

**WIT.** `stube:core/notify` leaves the household transaction implicit in the host call context, as `activity` does, where D9 passes a borrowed resource. `NotifyError` has a `Storage` variant for a failed write, which D4 lacks.

**Surface.** REST: `GET /api/v1/notifications`, `POST /api/v1/notifications/read`, `DELETE /api/v1/notifications/{id}`, `GET|PATCH /api/v1/notifications/preferences`. MCP: `core_list_notifications`, which returns what the REST list returns. There is no detail route yet: the list carries all the web list shows. Marking read, dismissal and preferences have no tool yet; each records a `ParityExemption` saying it waits for a later slice.

**A module marks its own notices read.** `Notify::mark_subject_read(tx, SubjectRead)`, whose module `ctx.notify()` fills in, marks that recipient's unread notifications of the calling module's kinds about `subject` read, in the producing transaction, so looking at the object clears its notice. There is no read event yet (below); the web list shows it at its next load.

**The web list fetches.** It loads when the desktop loads, when it is opened and when the page becomes visible. It publishes and subscribes to no notification event, so there is no `core/notification` authorization type yet. Live updates follow with the shell's shared event stream (client-architecture group 22).

**Shared with you.** Two module kinds in category `sharing` ("Shared with you"), built in this order after the first album notice: `photos.album-shared` ("An album was shared with you", change `photos-album-notices`) and `files.folder-shared` ("A folder was shared with you"). The subject is the album or folder, the actor the sharer, the `dedup_key` the share id. This replaces the core kind `core.share-received`; another module that wants such a notice adds its own kind to `sharing`.

**Who is told about a share.** Every account that can view the object because of it, and could not before, except the sharer: the person, the members of a group, or every member of the household. So a change of role tells nobody, and people who join the household later are not told. Only the share's own transaction knows who had access before, so `dev.stube.core.share.created` gains `actor` and `newly_viewing`, the accounts that gained `view` through this share (both additive). The sending module still checks `view` when it sends.

**Access is checked when the list is read.** A notification with a `subject` exists for its recipient only while the recipient can `view` that subject and the subject's module is on. Otherwise it is absent from the list, `unread_count`, marking read and dismissal. It is kept, and shows again if access returns. This holds for notices written before access ended. It replaces D5's `subject: null`.

**Pages do not tell what is hidden.** The list walks on past hidden rows until the page holds `limit` visible ones or no row is left, and sets `next_cursor` only when a further visible row exists. A short page or a cursor to nothing would tell a former viewer that the subject still exists. Each distinct subject is checked once per request.

**The count stays cheap.** `unread_count` walks the unread rows newest first, asks about each distinct subject once per request, remembers the answer, and stops at 100. The field is capped at 100 and clients show "99+". This holds for the list and for the answer to marking read.

**Stored text names nothing.** A title or body holds no name of an object or a person, because a stored name outlives the access to it. The reader sees names from the live `subject` summary and `actor`. Each producer proves this with a test.

**Who sees what.** A notification is its recipient's, in the household it was written in. No route or tool lets an owner or an administrator read another account's notifications, whether they were read, or when. The household export holds each member's switches and nothing else, so whoever may export the household can see who switched a category off. Whoever runs the server can read the database, as with all household data.

**When access ends or data goes.**

| What happens | What happens to the notice |
| --- | --- |
| A share is removed, or the person leaves a household share | Hidden, by the read check |
| The same access is given again | Shown again |
| The subject is deleted | Deleted (`*.deleted` subscriber) |
| The recipient dismisses it | Kept and marked dismissed, unseen everywhere, so its dedup key still stops a redelivered event; retention deletes it |
| The person leaves the household | Deleted, with their preferences |
| The household is deleted, or a module's data is purged | Deleted |
| 90 days pass | Deleted by the daily job |

**The bell comes last.** The server reports `features.notifications` only from the change that sends the first notice, so no released build shows a bell that stays empty.

**The Hub app.** The list is in Hub only. A bell in the top bar, on every tab, opens it; there is no row under Settings. Hub shows the bell only when discovery has the `notifications` object (D6), which the server publishes together with `features.notifications`, so that release also has read, dismiss and preferences. Hub reads discovery at start and on each return, through `DiscoveryAvailability`, and asks nothing of a server without the object. It does not add the object to the stored `ServerInfo`.

- The unread count is read at start, on return and, at most once a minute, when a page over the tabs closes. A read that fails keeps the last count. There is no polling and no push.
- Opening the list marks nothing read. Tapping a notice asks `POST /objects/resolve` for its subject: a subject the account can no longer see takes the row off the list with "This is no longer available"; otherwise the notice is marked read and the album opens in Photos, or the folder in Files.
- Each row has a Dismiss button, without undo. A notice that is already gone just leaves the list; any other failure keeps the row and says so. "Mark all read" sends `all: true`, so it covers pages not yet read, and shows while the count is above zero. A page read across one of these changes is read again, so a late answer cannot bring a row back.
- A settings button on the list opens one switch per category the preferences route lists, under "Notify me about". A switch applies at once, patches only its own category and goes back when the server refuses. It decides which new notices are written; those already listed stay. The switches close with the list on sign-out and household switch. There is no row under Settings, as for the list.
- The list is kept in memory only and is dropped on sign-out and on a household switch. A switch that fails reads it again at once.
- A page that cannot be read leaves what was read on screen, with words that hold whether the phone is offline or the server refused. Retry reads the page that failed.
- The bell counts unread notices. The Photos tab counts albums with something new. Both stay: the bell is spoken as "Notifications, 3 unread", the tab as "2 new".

## Problem types

| Type                                                | Status | Used when                                                                                  |
| --------------------------------------------------- | ------ | ------------------------------------------------------------------------------------------ |
| `urn:stube:problem:egress:destination-not-allowed`  | 422    | scheme, port, host, address, userinfo or redirect refused by policy                         |
| `urn:stube:problem:egress:upstream-failed`          | 502    | DNS, connect, TLS or protocol failure                                                       |
| `urn:stube:problem:egress:upstream-timeout`         | 504    | the call exceeded its timeout                                                               |
| `urn:stube:problem:egress:response-too-large`       | 502    | response exceeded the size limit                                                            |
| `urn:stube:problem:egress:too-many-redirects`       | 502    | redirect limit exceeded                                                                     |
| `urn:stube:problem:egress:busy`                     | 503    | the caller's concurrency limit stayed full for `timeout`                                    |
| `urn:stube:problem:mail:not-configured`             | 503    | mail requested and `[mail] host` is unset                                                   |
| `urn:stube:problem:mail:delivery-failed`            | 502    | admin test mail could not be delivered (`reason` extension)                                 |
| `urn:stube:problem:notify:web-push-not-configured`  | 503    | push registration while `[notify.web_push] enabled` is false                                |
| `urn:stube:problem:notify:subscription-limit`       | 409    | the account is at `max_subscriptions_per_account`                                           |

Core types used: `validation` 400 (bad subscription, unknown category, bad cursor, bad mark-read body, invalid recipient address), `unauthenticated` 401, `step-up-required` 401, `household-required` 403, `forbidden` 403, `not-found` 404, `idempotency-key-reused` 422, `rate-limited` 429 (mail limits, with `Retry-After`), `internal` 500.

## Amendments to other changes

This change states, and its tasks carry out, these amendments; it edits no other change's folder.

- **core-foundation.** (1) D2 "Capabilities": `notify`, `mail` and `http_outbound` now have providers; only `scratch` stays reserved. (2) D2 `Hosts` gains the pattern grammar of D2 here. (3) D3 reserved ids gain `egress`, `mail`, `notify`. (4) D12 discovery gains the top-level `notifications` object (already allowed as "capability objects"). (5) `CoreModule` declares `HttpOutbound(Any)`, `Notify` and `Mail`. Minor contract bump.
- **identity.** (1) Group 11 task 11.1 (the SSRF-safe egress client inside identity) is replaced by `stube-egress`; identity calls `Egress::for_core("identity")` with options `ports: [443]`, `max_redirects: 0`, `timeout: 5 s`, `max_response_bytes: 5 KiB` for client-metadata fetches, and `core/identity` is the caller name for federation discovery and JWKS. The identity requirement "Non-goal: email delivery" is lifted for invitations only. (2) `POST /api/v1/household/invitations` accepts an optional `email`; when present, `Mail::enqueue` (`core.invitation`) runs in the invitation's transaction; the response gains `email: "queued"`; with mail unconfigured the request fails 503 `urn:stube:problem:mail:not-configured` and creates nothing. (3) `stube-identity` implements `AccountContacts` (display name and verified email).
- **authorization.** The `dev.stube.core.share.created` event data gains `actor` (the sharer's account global ID; additive).
- **jobs-and-events, api-gateway, mcp-host, search-and-activity, blob-storage.** No amendment; they are used as published.

## Cross-change needs

What this change needs from the other MVP changes (listed, not specified here):

- **client-architecture.** The notifications tray in the shell: lists `GET /api/v1/notifications`, subscribes the shared event stream to the CloudEvent types `dev.stube.core.notification.*` (`created`, `read`, `dismissed`; no `StateChange` collection exists for them), marks read, dismisses, shows the unread badge. A service worker served at the origin root with a `push` handler (parse the D6 payload, show the notification) and a `notificationclick` handler (open `url`). Registration of a push subscription for each household the person opts into, using `notifications.web_push.vapid_public_key` from discovery (browsers need a secure context, so this depends on HTTPS from distribution). Handling of the shell URLs `/?open=<global id>` and `/?notifications=<notification id>` (resolve through `POST /api/v1/objects/resolve`, open the object's window) and `?notifications=<id>`. The preferences screen (Settings app) driven by `GET|PATCH /api/v1/notifications/preferences`. The invitation form's optional email field, and the admin mail status and test button.
- **mobile-apps.** Optional: UnifiedPush registration against the same endpoint (D8) and an in-app notification list; nothing is required for the MVP.
- **distribution.** TrueNAS app options and documentation for `[mail]` (host, port, security, username, password as a secret file), `[notify.web_push]` (`enabled`, `contact`), `[http_outbound] extra_ca_file` and `private_allow`; outbound network access from the server container (DNS, 443, the SMTP port); CA certificates in the image.
- **files, photos, music.** None required. Each may contribute `NotificationKind`s (for example a failed external-mount scan to household admins) through the normal contribution registry.

## Data portability

Nothing new lands on disk. Notifications, push subscriptions and the mail outbox are transient and device- or delivery-bound; they are not exported (subscription endpoints are capability URLs; outbox rows are wiped after delivery). Preferences are small household data: `stube-notify` contributes an `Exporter` that writes `core/notification-preferences.json` (JSON, one object per account global ID) into the household export. The VAPID private key lives sealed in the database and is covered by the existing advice to back up the master key file with the database.

## Risks / Trade-offs

- **Egress guard bypass through a misparsed URL or a resolver quirk** → one URL parse per hop feeds both classification and connect; the peer address is re-checked before any byte is written; a table-driven test per blocked range and per literal encoding; the operator allow-list needs named callers.
- **Operators add overly broad `private_allow` entries** → entries require explicit callers and a CIDR; no wildcard switch; the startup log lists every active entry.
- **Push services see metadata** → off by default; payload encrypted end to end; `push_preview` for lock screens; documented.
- **Notification text can outlive access** (stored title after an unshare) → text is only what the person was already shown; subject summaries are live and filtered; subject deletion removes the rows; 90-day retention.
- **Email abuse through invitations** → only owners and admins can invite (identity), per-household and per-recipient limits, one recipient per message, no caller-chosen test address.
- **`dev.stube.*.*.deleted` makes `stube-notify` a subscriber to every module's deletions** → one indexed `DELETE` per event (`notifications_subject`); the same cost class as the search and activity subscribers.
- **Preferences are per household, so a person re-sets them per household** → matches core-foundation's settings; a global default is a later extension.
- **At-most-once pushes under failure** → push is best effort by nature; retries cover transient failures, not loss at the push service; in-app rows are the source of truth.
- **Default push-service host list can go stale** → the list is configuration, not code; a registration failure names the rejected host.

## Migration Plan

- Migrations `0001_notify.sql` (source `core/notify`) and `0001_mail.sql` (source `core/mail`) are forward-only and schema-only, use only the core-foundation RLS helpers, and create nothing in `m_*` schemas. Startup refuses a database whose recorded migrations are unknown (core-foundation D6).
- Deploy: no configuration needed for in-app notifications; add `[mail]` and `[notify.web_push]` to enable the rest. Modules that declared `notify`, `mail` or `http_outbound` and could not start before now start.
- Identity is migrated in the same release: its egress module is deleted after `stube-egress` passes the moved tests (task group 8).
- Rollback follows R23: restore the pre-upgrade backup and start the previous binary. For this first release, rollback is `DROP TABLE core.notifications, core.notification_preferences, core.push_subscriptions, core.push_vapid, core.mail_outbox` and removing their `core.schema_migrations` rows. Push subscriptions are not recreated by a rollback; clients register again.

## Open Questions

- `Authz::write` takes an `actor: &Principal`. Notify writes the recipient tuple from jobs and event handlers that have no human actor; the intended answer is the host-minted service principal for the job or event scope (`core-mint`), as other core writers use. authorization's task 1.x fixes the exact shape; this change adapts.
- `list_subjects(core/group:<id>, "member")` must accept a relation name as the permission argument for the group expansion in D10. authorization D8 resolves names through `Ref`, which suggests it does; the derivation task's first test proves it, and the group case is dropped (account subjects only) if it does not.
- The default `allowed_endpoint_hosts` list names the push services current at writing; the first implementation task confirms each against the vendors' documentation.
