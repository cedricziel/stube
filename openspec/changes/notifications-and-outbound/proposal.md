# Proposal

## Why

core-foundation reserves the capabilities `notify`, `mail` and `http_outbound` but has no provider for them, so a module that declares one cannot start. Three MVP needs depend on them:

- **Identity** must fetch upstream OIDC discovery and JWKS documents and client ID metadata documents from the internet, and must send invitation emails. Its own plan (identity group 11) builds a one-off SSRF guard inside the identity crate.
- **Files and sharing** must tell a person that something was shared with them, in the web desktop (tray, Web Push) and by email for people who rarely open it. Authorization already emits `dev.stube.core.share.created`; nothing turns it into a message.
- **Web Push** posts to URLs that a user's browser chose. Those URLs are untrusted input, so the push sender is the sharpest SSRF candidate in the system and must use the same guarded client as everything else.

Without one shared egress guard, each of these re-implements "fetch a URL safely" or "send a message", and the next module (Calendar with ICS subscriptions and iMIP) would do it a third time.

## Delivery in slices

**Slice 1 ships first and alone:** a person sees in the web desktop that a shared album has new photos (change `photos-album-notices`), with the inbox, its list over REST and MCP, and a switch per category. A second module sender, Files' "a folder was shared with you", follows it; Photos and Files are the two modules that need the core service. Slice 1 sends nothing outside the server and adds no setting.

**Next, open:** the inbox on the phone and in the Hub app. **Later:** live updates, `mail`, Web Push, `http_outbound` and the new-member notice. Design D13 says what is where.

## What Changes

- **`http_outbound` provider (new core crate `stube-egress`).** One HTTP client for modules and core crates: schemes, ports and userinfo restricted; private, loopback, link-local and other non-global addresses refused unless the instance configuration allow-lists a range for named callers; a single guarded DNS resolution pinned to the connection plus a peer-address check (DNS rebinding defence); manual redirects re-validated per hop; time, request-size, response-size and concurrency limits that a caller may only tighten; per-module host allowlists from the manifest (`Hosts::Allow`). Identity's one-off guard moves into it.
- **`mail` provider (new core crate `stube-mail`).** SMTP submission (RFC 6409) with STARTTLS or implicit TLS and mandatory certificate validation; a transactional outbox (`Mail::enqueue(&mut HouseholdTx, …)`) whose content is sealed and wiped after delivery; data-driven `MailTemplate` contributions rendering plain text plus HTML with escaping; per-household and per-recipient rate limits; retries for transient failures only. Core templates: `core.invitation`, `core.notification`. Bounce handling is out of scope.
- **`notify` provider (new core crate `stube-notify`).**
  - Per-account, per-household in-app notifications: `Notify::send`, stored, listed, marked read, dismissed, streamed to clients as client-visible CloudEvents `dev.stube.core.notification.created|read|dismissed` over the existing `GET /api/v1/events` stream, delivered only to the recipient.
  - Notification preferences per household and account: channels `in_app`, `push`, `email` per category, plus `push_preview`.
  - Web Push (RFC 8030, VAPID RFC 8292, message encryption RFC 8291) for the web desktop; opt-in per instance. Mobile push is out of scope except that the same sender serves UnifiedPush endpoints with no extra server code (design D8).
  - Core-derived notifications: share received (from `dev.stube.core.share.created`) and member joined (from `dev.stube.core.membership.created`).
- **SDK surface (additive, next minor contract version):** `stube_sdk::http_outbound`, `stube_sdk::mail`, `stube_sdk::notify` modules, accessors `ctx.http_outbound()`, `ctx.mail()`, `ctx.notify()` gated by the matching capability, contribution kinds `MailTemplate` and `NotificationKind`, the `AccountContacts` trait, and the reserved module ids `egress`, `mail`, `notify`. WIT interfaces for all three.
- **Amends** core-foundation (providers, reserved ids, discovery object), identity (egress guard moves, invitation email, `AccountContacts`) and authorization (`actor` in the share event). See design.md "Amendments".

Placement: **core.** A core addition must name two or more modules that need it:

| Service         | Needed by (MVP)                                                                                                                     | Needed by (declared later)                                       |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `http_outbound` | identity (federation discovery, JWKS, token endpoint, client ID metadata documents), `stube-notify` (Web Push)                      | calendar (ICS subscriptions), music (artwork lookups, if any)    |
| `mail`          | identity (invitations), `stube-notify` (email channel, share notices)                                                               | calendar (iMIP invitations)                                      |
| `notify`        | core sharing (share received), identity (member joined), files and photos (optional kinds, for example a failed external-mount scan) | calendar (reminders)                                             |

Files, Photos and Music need none of the three directly in the MVP; they gain share notices without declaring a capability. Photos and Music artwork lookups are not specified: no MVP spec needs an external lookup, and the allowlist mechanism lets a module add one later.

REST endpoints added:

- Notifications: `GET /api/v1/notifications`, `GET /api/v1/notifications/{id}`, `POST /api/v1/notifications/read`, `DELETE /api/v1/notifications/{id}`.
- Preferences: `GET|PATCH /api/v1/notifications/preferences`.
- Web Push: `GET|POST /api/v1/notifications/push/subscriptions`, `DELETE /api/v1/notifications/push/subscriptions/{id}`.
- Mail (instance admin): `GET /api/v1/admin/mail`, `POST /api/v1/admin/mail/test`.
- Amended (identity): `POST /api/v1/household/invitations` accepts an optional `email`.
- `GET /.well-known/stube` gains a top-level `notifications` object.

MCP tools added: `core_list_notifications`, `core_mark_notifications_read`, `core_get_notification_preferences`, `core_update_notification_preferences`. Dismissal, push subscriptions and the mail admin endpoints are REST-only (design D11).

Problem types added: `urn:stube:problem:egress:{destination-not-allowed,upstream-failed,upstream-timeout,response-too-large,too-many-redirects,busy}`, `urn:stube:problem:mail:{not-configured,delivery-failed}`, `urn:stube:problem:notify:{web-push-not-configured,subscription-limit}`. Configuration sections `[http_outbound]`, `[mail]`, `[notify]`.

CloudEvents: emits `dev.stube.core.notification.created`, `.read`, `.dismissed`; consumes `dev.stube.core.share.created`, `dev.stube.core.membership.created`, `dev.stube.core.membership.removed`, `dev.stube.core.household.deleted`, `dev.stube.core.module.purged` and `dev.stube.*.*.deleted`.

## Standards

- Web Push: RFC 8030 (generic event delivery over HTTP push), RFC 8291 (message encryption), RFC 8188 (`aes128gcm` content coding), RFC 8292 (VAPID), the W3C Push API `PushSubscription` JSON form for registration, and UnifiedPush (a Web Push profile) for self-hosted distributors.
- Mail: RFC 6409 (message submission), RFC 5321 (SMTP), RFC 3207 (STARTTLS), RFC 8314 (implicit TLS), RFC 4954 (SMTP AUTH), RFC 5322 (message format), RFC 2045 to 2049 and RFC 2047 (MIME, encoded words), RFC 3834 (`Auto-Submitted`).
- Egress: RFC 3986 (URIs), RFC 9110 (HTTP semantics, redirects), RFC 6890 (IANA special-purpose address registries), RFC 1918, RFC 6598, RFC 4193, RFC 7050 (NAT64), OWASP SSRF prevention guidance. No standard defines SSRF protection or DNS rebinding defence; the design follows the OWASP guidance.
- RFC 9457 problem details, CloudEvents 1.0, RFC 7396 JSON Merge Patch (preferences), IETF Idempotency-Key header.

## Capabilities

### New Capabilities

- `http-outbound`: the guarded egress client, manifest allowlists, instance allow-lists for private ranges, DNS rebinding defence, redirects, limits and errors.
- `mail`: SMTP submission, transactional outbox, templates, rate limits, retries and the instance admin status and test endpoints.
- `notifications`: producer API, kinds, storage, list, read and dismiss, per-recipient event stream, core-derived notifications, retention and lifecycle.
- `notification-preferences`: categories, channels, resolution and the preferences API.
- `web-push`: VAPID identity, subscription registration, RFC 8291 encryption, delivery and UnifiedPush compatibility.

### Modified Capabilities

None (no main specs exist yet; amendments to other changes are stated in design.md).

## Non-goals

- **Native mobile push** through FCM or APNs. Each requires app credentials tied to one publisher and a third-party sender, which a self-hosted instance cannot provide. The mobile-apps change may register UnifiedPush endpoints (design D8); nothing else is promised.
- **Bounce handling** (VERP, DSN parsing), suppression lists, DKIM signing, SPF or DMARC alignment, an SMTP server, inbound mail, SMTPUTF8 addresses, email digests and per-user email templates.
- **Localization** of notification text and mail templates (English only in the MVP; clients can map `kind` to their own strings).
- **SMS, chat webhooks and other channels**; an outbound webhook API for users.
- **Outbound proxies** and per-module instance-level narrowing of manifest allowlists (the configuration is a future extension).
- **Notification digests, quiet hours and per-conversation muting.**
- Web UI and Flutter screens (client-architecture and mobile-apps own them).

## Impact

- New crates `server/crates/stube-egress`, `stube-mail`, `stube-notify` (`kind = "core"`), wired into the `core` pseudo-module; new types in `server/crates/stube-sdk`; discovery and wiring in `server/crates/stube`.
- New schema objects in `core` (`core.notifications`, `core.notification_preferences`, `core.push_subscriptions`, `core.push_vapid`, `core.mail_outbox`), tenant-isolated through the core-foundation helpers.
- New dependencies: `hyper`, `hyper-util`, `hyper-rustls`, `ipnet` (egress); `lettre` (mail); `p256`, `hkdf`, `aes-gcm`, `jsonwebtoken` (push). `stube-identity` loses its private egress module.
- The OpenAPI document grows; the Dart client in `clients/` is regenerated. The `stube-module` skill and the `verify` skill are updated.
- Operators gain `[mail]`, `[notify]`, `[http_outbound]` configuration; Web Push and mail are off until configured.
