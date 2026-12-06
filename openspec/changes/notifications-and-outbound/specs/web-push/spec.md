# Spec Delta

## Purpose

Delivers notifications to the web desktop (and to UnifiedPush distributors) as Web Push messages: opt-in per instance, authenticated with VAPID, encrypted per RFC 8291, sent only to allow-listed push services through the guarded egress client, and removed when a member leaves.

## ADDED Requirements

### Requirement: Opt-in and VAPID identity

Web Push SHALL be disabled unless `[notify.web_push] enabled` is `true`; enabling it without a `mailto:` or `https:` `contact` SHALL fail startup naming `notify.web_push.contact`. At first start with it enabled the system SHALL generate an ECDSA P-256 key pair, keep the private key sealed under the master key in `core.push_vapid`, and publish the public key in discovery as `notifications.web_push.vapid_public_key` (base64url, uncompressed point).

#### Scenario: Disabled by default

- **WHEN** the instance has no `[notify.web_push]` section
- **THEN** discovery has no `notifications.web_push` and `POST /api/v1/notifications/push/subscriptions` answers 503 with problem type `urn:stube:problem:notify:web-push-not-configured`

#### Scenario: Missing contact

- **WHEN** `enabled = true` and `contact` is unset
- **THEN** startup fails naming `notify.web_push.contact`

#### Scenario: Key persists

- **WHEN** the server restarts with Web Push enabled
- **THEN** discovery returns the same `vapid_public_key` as before the restart

#### Scenario: Private key sealed

- **WHEN** `core.push_vapid` is read directly from the database
- **THEN** the private key is not present in clear text

### Requirement: Subscription registration

`POST /api/v1/notifications/push/subscriptions` SHALL accept the W3C `PushSubscription` JSON (`endpoint`, optional `expirationTime`, `keys.p256dh`, `keys.auth`) and an optional `label` (at most 64 characters) and register it for the caller in the token's household. An existing endpoint SHALL be updated and answer 200, a new one 201. At most `max_subscriptions_per_account` (default 10) per household; one more SHALL answer 409 `urn:stube:problem:notify:subscription-limit`.

#### Scenario: Register a browser

- **WHEN** a member registers a subscription whose endpoint host is `fcm.googleapis.com`
- **THEN** the response is 201 with `id`, `endpoint_host` and `label` and no keys

#### Scenario: Re-register the same endpoint

- **WHEN** the same endpoint is registered again with a new label
- **THEN** the response is 200 and the account still has one subscription for it

#### Scenario: Subscription limit

- **WHEN** a member with 10 subscriptions registers an eleventh endpoint
- **THEN** the response is 409 with problem type `urn:stube:problem:notify:subscription-limit`

#### Scenario: Retried registration

- **WHEN** the request is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned and one subscription exists

#### Scenario: Share-link principal

- **WHEN** a share-link token calls the endpoint
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Subscription validation

Registration SHALL fail with 400 `urn:stube:problem:validation` and a JSON Pointer for an endpoint that is not an `https` URL of at most 2048 characters without userinfo, whose host does not match `allowed_endpoint_hosts` (default `fcm.googleapis.com`, `*.push.services.mozilla.com`, `*.push.apple.com`, `*.notify.windows.com`) or whose port is not 443 (or allowed by a `private_allow` entry for `core/notify`); for a `p256dh` that is not a P-256 point; and for an `auth` that is not 16 bytes.

#### Scenario: Host not allowed

- **WHEN** a member registers `https://evil.example.net/push/abc`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/endpoint` and nothing is stored

#### Scenario: Internal address behind an allowed-looking name

- **WHEN** an operator allow-listed `ntfy.example.org` and it resolves to `10.0.0.5` without a `private_allow` entry
- **THEN** registration succeeds (the host matches) and the first delivery fails with egress `DestinationNotAllowed`, deleting the subscription

#### Scenario: Plain HTTP or userinfo

- **WHEN** a member registers `http://fcm.googleapis.com/x` or `https://u:p@fcm.googleapis.com/x`
- **THEN** each response is 400 with problem type `urn:stube:problem:validation` pointing at `/endpoint`

#### Scenario: Invalid keys

- **WHEN** `p256dh` is 64 bytes or not on the curve, or `auth` is 8 bytes
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/keys/p256dh` or `/keys/auth`

### Requirement: Subscription storage

The endpoint, `p256dh` and `auth` SHALL be stored sealed, and no response SHALL expose them; responses expose only `endpoint_host`.

#### Scenario: Keys sealed at rest

- **WHEN** `core.push_subscriptions` is read directly from the database
- **THEN** the endpoint path, `p256dh` and `auth` are not present in clear text

### Requirement: Listing and removing subscriptions

`GET /api/v1/notifications/push/subscriptions` SHALL list the caller's own subscriptions in the token's household (`id`, `endpoint_host`, `label`, `created_at`, `last_success_at`, `expires_at`). `DELETE /api/v1/notifications/push/subscriptions/{id}` SHALL delete the caller's own subscription with 204; another account's or an unknown id SHALL answer 404 with problem type `urn:stube:problem:not-found`. These routes SHALL be REST-only.

#### Scenario: Own subscriptions only

- **WHEN** members A and B each have subscriptions and A lists
- **THEN** only A's are returned

#### Scenario: Delete another member's subscription

- **WHEN** member B deletes a subscription of member A in the same household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and A's subscription remains

#### Scenario: Retried delete

- **WHEN** a delete is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

#### Scenario: Not an MCP tool

- **WHEN** an MCP client lists tools
- **THEN** no tool lists, creates or deletes push subscriptions

### Requirement: Message encryption

Every push payload SHALL be encrypted with `aes128gcm` (RFC 8188) and the key agreement of RFC 8291: a fresh ECDH P-256 key pair and random 16-byte salt per message, IKM from HKDF-SHA-256 over the shared secret, the subscription's `auth` secret and the key info `"WebPush: info" ‖ 0x00 ‖ ua_public ‖ as_public`, and one record of size 4096 with delimiter `0x02`. The plaintext SHALL NOT exceed 2048 bytes.

#### Scenario: RFC 8291 test vector

- **WHEN** the encryption runs with the example inputs of RFC 8291 (user agent key, auth secret, salt, application server key, plaintext)
- **THEN** the output equals the example ciphertext of the RFC

#### Scenario: Fresh keys per message

- **WHEN** two messages are encrypted for one subscription
- **THEN** their salts and application server public keys differ

#### Scenario: Oversized body

- **WHEN** a notification body would make the payload 3000 bytes
- **THEN** the body is truncated so the plaintext is at most 2048 bytes and the message is sent

### Requirement: VAPID authorization

Each delivery SHALL carry `Authorization: vapid t=<jwt>, k=<public key>` (RFC 8292) where the JWT is ES256-signed with the instance key and has claims `aud` (the scheme and host of the endpoint), `exp` (at most 12 hours ahead) and `sub` (the configured contact).

#### Scenario: Claims

- **WHEN** a push is sent to `https://fcm.googleapis.com/wp/abc`
- **THEN** the JWT verifies with the published public key, `aud` is `https://fcm.googleapis.com`, `exp` is at most 12 hours ahead and `sub` equals the configured contact

#### Scenario: Reuse per audience

- **WHEN** two pushes go to endpoints of the same push service within an hour
- **THEN** the same JWT may be reused and each carries a valid `exp`

### Requirement: Delivery through the guarded egress client

Pushes SHALL go through `HttpOutbound` as caller `core/notify` with `max_redirects` 0, a 10-second timeout, a 16 KiB response limit and port 443 unless `private_allow` says otherwise, carrying `Content-Encoding: aes128gcm`, `TTL` from the kind's `ttl` and `Urgency` from its `urgency` (RFC 8030). Before each send the endpoint host SHALL be checked against the current `allowed_endpoint_hosts` and the `expirationTime`; a subscription that fails either SHALL be deleted unsent.

#### Scenario: Headers

- **WHEN** a notification of a kind with `ttl` 86400 s and `urgency` `High` is pushed
- **THEN** the request has `TTL: 86400`, `Urgency: high`, `Content-Encoding: aes128gcm` and a `vapid` authorization

#### Scenario: Redirect refused

- **WHEN** the push service answers `307` to another host
- **THEN** the redirect is not followed and the job records a permanent `push-rejected` failure for that subscription

#### Scenario: Host removed from the allowlist

- **WHEN** the operator removes a host from `allowed_endpoint_hosts` and a stored subscription uses it
- **THEN** the next delivery deletes the subscription and sends nothing

#### Scenario: Expired subscription

- **WHEN** a subscription's `expirationTime` has passed
- **THEN** the next delivery deletes it and sends nothing

### Requirement: Push service responses

Delivery SHALL be one job `core.push-send` per notification and subscription. `201` SHALL record `last_success_at` and reset `failures`; `404` and `410` SHALL delete the subscription; `413` SHALL fail permanently with `payload-too-large`; `400`, `401` and `403` SHALL fail permanently with `push-rejected`, increase `failures` and delete the subscription after five consecutive failures; `429`, `5xx`, timeouts and connection errors SHALL be retried, honouring `Retry-After`, up to six attempts.

#### Scenario: Success

- **WHEN** the push service answers `201`
- **THEN** the job succeeds and `last_success_at` is set

#### Scenario: Gone subscription

- **WHEN** the push service answers `410`
- **THEN** the subscription is deleted and the job succeeds without retry

#### Scenario: Rate limited by the push service

- **WHEN** the push service answers `429` with `Retry-After: 120`
- **THEN** the job is retried no earlier than 120 seconds later

#### Scenario: Persistent rejection

- **WHEN** a subscription gets `403` on five consecutive notifications
- **THEN** it is deleted after the fifth

#### Scenario: One endpoint failing does not repeat the others

- **WHEN** an account has two subscriptions and the first fails transiently
- **THEN** only the first is retried and the second is not sent twice

### Requirement: Membership removal and preview

A removed member SHALL receive no push: `dev.stube.core.membership.removed` deletes that account's subscriptions in the household before any queued `core.push-send` job opens them, and a job that finds no subscription SHALL finish without sending. With `push_preview` false the payload SHALL carry the generic title and empty body.

#### Scenario: Member removed with queued pushes

- **WHEN** a member is removed while a `core.push-send` job for them is queued
- **THEN** the job finds no subscription and sends nothing

#### Scenario: Payload content

- **WHEN** a push is delivered with `push_preview` true
- **THEN** the decrypted payload has `id`, `kind`, `title`, `body`, `url` and `ts`, and `url` is the notification's open link relative to the origin

### Requirement: UnifiedPush compatibility

The sender SHALL accept a subscription from any push endpoint whose host the operator added to `allowed_endpoint_hosts` (and, for a LAN host, to `private_allow` for `core/notify`), including UnifiedPush distributors that provide RFC 8291 key material, without any distributor-specific code path. Native FCM and APNs registrations SHALL NOT be accepted.

#### Scenario: Self-hosted distributor

- **WHEN** the operator lists `ntfy.example.org` in `allowed_endpoint_hosts` and a client registers an endpoint on it with a valid key pair
- **THEN** registration succeeds and a notification is delivered with the same encryption and headers as for a browser

#### Scenario: Distributor on the LAN

- **WHEN** the distributor resolves to `192.168.1.20` and `private_allow` lists `192.168.1.0/24` for `core/notify`
- **THEN** delivery proceeds, and without that entry delivery fails with `DestinationNotAllowed`

#### Scenario: FCM registration token

- **WHEN** a client submits a bare FCM registration token instead of a Web Push endpoint
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/endpoint`
