# Spec Delta: authentication

## Purpose

Defines how a person proves who they are to Stube: passkeys first, password plus TOTP as fallback, recovery codes, the server-rendered login pages, browser sessions, brute-force throttling and step-up re-authentication.

## ADDED Requirements

### Requirement: Passkey sign-in

The login page SHALL offer passkey sign-in with discoverable credentials and conditional mediation, so no username is needed. The relying party ID SHALL be the host of `public_url`; user verification SHALL be required. A successful assertion for an active account creates a browser session.

#### Scenario: Passkey login

- **WHEN** a person selects a registered passkey on `/login` and the assertion verifies
- **THEN** the server sets the session cookie and redirects to the pending authorization request or `/`

#### Scenario: Unknown or revoked passkey

- **WHEN** the assertion names a credential ID that is not registered or was deleted
- **THEN** the page shows the generic login failure message and no session is created

#### Scenario: Disabled account

- **WHEN** an assertion verifies for a disabled account
- **THEN** the page shows the same generic login failure message

### Requirement: Passkey signature counter check

The server SHALL store each passkey's signature counter and, when the asserted or the stored counter is non-zero, reject an assertion whose counter does not exceed the stored value, marking the passkey as possibly cloned (WebAuthn Level 3 §6.1.1 and the `signCount` step of §7.2). A passkey whose stored and asserted counters are both 0 (an authenticator that never increments, such as a synced passkey) is exempt.

#### Scenario: Counter regression

- **WHEN** an assertion arrives with counter 5 for a passkey whose stored counter is 9
- **THEN** sign-in fails with the generic message and the passkey is flagged in `GET /api/v1/me/passkeys`

#### Scenario: Counter that never increments

- **WHEN** a passkey registered with counter 0 asserts with counter 0 again
- **THEN** the assertion is accepted and the passkey is not flagged

### Requirement: Possibly cloned passkeys stay blocked

Once a passkey is marked possibly cloned, the server SHALL reject every later assertion for that credential ID with the generic failure message, including one whose counter exceeds the stored value, because the authenticator that keeps the higher counter may be the clone. The flag is cleared only by deleting the passkey.

#### Scenario: Higher counter after a clone signal

- **WHEN** a passkey is flagged possibly cloned and a later assertion for the same credential ID arrives with counter 12, above the stored 9
- **THEN** sign-in fails with the generic message, no session is created and the stored counter is not updated

### Requirement: Passkey management

An account SHALL be able to register additional passkeys (`POST /api/v1/me/passkeys/registration` then `/finish`), name them, list them with creation and last-use time, and delete them, each requiring step-up. Deleting the last credential SHALL be refused unless a password with TOTP remains, except that a passkey flagged possibly cloned can always be deleted; an account left without a sign-in method by that deletion can only sign in with a recovery code or an admin recovery link.

#### Scenario: Register a second passkey

- **WHEN** an account with recent authentication completes a registration ceremony
- **THEN** the response is 201 and the passkey appears in `GET /api/v1/me/passkeys`

#### Scenario: Delete the only credential

- **WHEN** an account whose only credential is one passkey deletes it
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict`

#### Scenario: Delete the only credential when it is possibly cloned

- **WHEN** an account whose only credential is one passkey flagged possibly cloned deletes it with step-up
- **THEN** the response is 204, the passkey is removed and its credential ID no longer signs in

#### Scenario: Delete another account's flagged passkey

- **WHEN** an account deletes a possibly cloned passkey ID that belongs to a different account
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and nothing is deleted

#### Scenario: Registration without step-up

- **WHEN** the token's `auth_time` is older than 10 minutes
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required` and `WWW-Authenticate: Bearer error="insufficient_user_authentication", max_age=600`

#### Scenario: Retried passkey deletion

- **WHEN** `DELETE /api/v1/me/passkeys/{id}` is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

### Requirement: Password requires TOTP

An account SHALL only hold a password credential together with an enrolled TOTP authenticator (RFC 6238, SHA-1, 6 digits, 30 s step). Setting a password through `PUT /api/v1/me/password` SHALL require a valid TOTP code from the authenticator being enrolled in the same request. Passwords are 12 to 128 characters.

#### Scenario: Set password with TOTP

- **WHEN** an account with recent authentication sends a 14-character password, a new TOTP secret confirmation and a valid code
- **THEN** the response is 204 and password plus TOTP login works

#### Scenario: Short password

- **WHEN** the password has fewer than 12 characters
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Retried password change

- **WHEN** `PUT /api/v1/me/password` is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned

### Requirement: Password sign-in

`/login/password` SHALL accept username, password and TOTP code in one form and create a session only when all three verify. Every failure SHALL show one generic message and take comparable time whether or not the username exists. A TOTP code SHALL be accepted at most once (no replay within its window) and within one step of clock drift.

#### Scenario: Correct credentials

- **WHEN** username, password and current TOTP code are correct
- **THEN** a session is created

#### Scenario: Wrong TOTP

- **WHEN** the password is correct and the TOTP code is wrong
- **THEN** the page shows the generic failure message, identical to an unknown username

#### Scenario: Replayed TOTP code

- **WHEN** a TOTP code that already signed in is submitted again in the same step
- **THEN** sign-in fails with the generic message

### Requirement: Recovery codes

An account SHALL be able to generate 10 single-use recovery codes (12 Crockford base32 characters, 60 random bits each) through `POST /api/v1/me/recovery-codes` (step-up required); generating replaces any previous set. Codes are shown once and never stored in plain text. `/login/recovery` with username and one code creates a restricted session that can only reach `/account/security`.

#### Scenario: Sign in with a recovery code

- **WHEN** a person submits a valid unused recovery code
- **THEN** the code is consumed and the session can reach only credential enrollment until a credential is enrolled

#### Scenario: Reused recovery code

- **WHEN** a consumed recovery code is submitted
- **THEN** sign-in fails with the generic message

#### Scenario: Retried generation

- **WHEN** `POST /api/v1/me/recovery-codes` is retried with the same `Idempotency-Key`
- **THEN** the stored response, kept sealed under the master key, returns the same codes and no third set is created

### Requirement: Recovery codes stored as keyed tags

The server SHALL store each recovery code only as an HMAC-SHA-256 tag under a key derived from the instance master key (`Sealer::derive("identity/recovery-code/v1", account_id)`), never as a bare or unsalted hash, so a database copy without the master key cannot test guesses offline.

#### Scenario: Database copy without the master key

- **WHEN** an attacker holds a dump of `core.recovery_codes` but not the master key file
- **THEN** no stored value equals any unkeyed hash of a code, and verifying a guess requires the derived key

#### Scenario: Recovery code from another account

- **WHEN** a person submits account A's username with an unused recovery code of account B
- **THEN** sign-in fails with the generic message and B's code stays unused

### Requirement: Brute-force throttling

The server SHALL throttle failed authentication: per submitted username 5 failed password, TOTP or recovery-code attempts per 15 minutes, counted the same way whether or not the username exists; per client IP 30 failures of any kind per 15 minutes. Failed passkey assertions count only per IP, so password guessing never blocks passkey sign-in. Throttled attempts fail without checking credentials. Accounts SHALL NOT be locked permanently.

#### Scenario: Username limit reached

- **WHEN** a sixth wrong password for the same username arrives within 15 minutes
- **THEN** the response is 429 with problem type `urn:stube:problem:rate-limited` and a `Retry-After` header, and the credentials are not evaluated

#### Scenario: No existence oracle

- **WHEN** six wrong passwords are sent for a username that does not exist
- **THEN** the sixth answer is the same 429 as for an existing account

#### Scenario: Passkey still works under password attack

- **WHEN** a username is throttled for password attempts and its owner signs in with a passkey from another IP
- **THEN** the passkey sign-in succeeds

#### Scenario: IP limit across accounts

- **WHEN** one IP submits 31 failed logins against different usernames within 15 minutes
- **THEN** the 31st attempt is answered with 429 `urn:stube:problem:rate-limited`

#### Scenario: Window passes

- **WHEN** 15 minutes pass after the last counted failure
- **THEN** correct credentials sign in again

### Requirement: Client IP determination

The server SHALL use the TCP peer address as the client IP, and SHALL use a forwarding header only when the peer is in `server.trusted_proxies`, reading only the header named by `identity.forwarded_header` (`x-forwarded-for` by default, or RFC 7239 `forwarded`). Login pages, OAuth endpoints, setup, invitations and device pages resolve the client IP with the same rule as the api-gateway rate limiter.

#### Scenario: Spoofed header

- **WHEN** a client not in `trusted_proxies` sends `X-Forwarded-For: 10.0.0.1`
- **THEN** throttling counts the TCP peer address, not 10.0.0.1

### Requirement: Right-most untrusted forwarded hop

From a trusted peer the client IP SHALL be the right-most forwarded hop that is not itself in `trusted_proxies`, so values a client prepended are ignored. When every hop is trusted the left-most hop is used; an unparseable or obfuscated hop (`unknown`, `_name`) makes the server fall back to the TCP peer.

#### Scenario: Forged prefix behind a trusted proxy

- **WHEN** a trusted proxy forwards a login failure with `X-Forwarded-For: 203.0.113.7, 198.51.100.20`, where the client sent `203.0.113.7` and the proxy appended the real peer `198.51.100.20`
- **THEN** the `login:ip` bucket is keyed by 198.51.100.20, and rotating the forged first value does not reset that bucket

#### Scenario: Client-supplied header the proxy does not write

- **WHEN** the proxies write `X-Forwarded-For` (the default) and a client behind them also sends `Forwarded: for=203.0.113.66`
- **THEN** the client IP comes from `X-Forwarded-For` and the `Forwarded` header is ignored

#### Scenario: Forwarded header behind two trusted proxies

- **WHEN** `identity.forwarded_header` is `forwarded`, the TCP peer and `10.0.0.2` are both in `trusted_proxies`, and the request carries `Forwarded: for=203.0.113.7, for=198.51.100.20, for=10.0.0.2`
- **THEN** the client IP is 198.51.100.20

### Requirement: Browser sessions

A login SHALL create a session referenced by a `__Host-stube_session` cookie (Secure, HttpOnly, SameSite=Lax, Path=/) holding 256 random bits; only its hash is stored. Sessions expire after 7 days idle or 30 days absolute. Sessions authenticate only the server-rendered pages, never `/api` or `/mcp`.

#### Scenario: Cookie on API

- **WHEN** a request to `/api/v1/me` carries a valid session cookie and no bearer token
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Idle expiry

- **WHEN** a session is used after 7 days without activity
- **THEN** the login page is shown and the session row is deleted

### Requirement: Session listing and sign-out

An account SHALL be able to list its browser sessions and refresh-token grants (client, household, created, last used, IP) through `GET /api/v1/me/sessions` and end any of them through `DELETE /api/v1/me/sessions/{id}`. Only a first-party Stube app SHALL be able to end one. `/logout` ends the current browser session.

#### Scenario: Sign out another device

- **WHEN** an account deletes a refresh-token grant from the list
- **THEN** the response is 204 and that refresh token family stops working

#### Scenario: Another account's session

- **WHEN** an account deletes a session ID that belongs to a different account
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Not a Stube app

- **WHEN** another OAuth client or a personal access token with `core:write` deletes one of the account's sessions
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the session keeps working

#### Scenario: Retried sign-out

- **WHEN** the deletion is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

### Requirement: Session-backed credential enrollment page

`/account/security` SHALL let a browser session register and delete passkeys, set a password with TOTP, and generate recovery codes, with the same rules as the `/api/v1/me` credential endpoints. A full session needs authentication within the last 10 minutes for changes; a restricted session (recovery code, recovery link, setup) may only add a first credential, after which it becomes a full session.

#### Scenario: Enroll after recovery code

- **WHEN** a restricted session from `/login/recovery` registers a passkey on `/account/security`
- **THEN** the passkey is stored and the session becomes a full session

#### Scenario: Restricted session cannot delete

- **WHEN** a restricted session tries to delete an existing passkey
- **THEN** the response is 403 and nothing is deleted

#### Scenario: Stale full session

- **WHEN** a full session that authenticated 30 minutes ago submits a change
- **THEN** the person is asked to sign in again and nothing changes

### Requirement: The authenticator key only on request

The enrollment page SHALL carry no authenticator key, `otpauth:` link or sealed enrolment until it is asked for. Only a restricted session gets one, from the "Set up authenticator app" form (CSRF protected, `no-store`) or with a refused password form. A full session is linked to Settings → Security.

#### Scenario: Key on request

- **WHEN** a restricted session opens `/account/security`
- **THEN** the page holds no key until the person chooses "Set up authenticator app", and holds none again when they come back

#### Scenario: Full session

- **WHEN** a full session opens `/account/security` or posts the set-up form
- **THEN** the answer holds no key, and the page links to Settings → Security

### Requirement: The authenticator key can be scanned

Where the account security page or an invitation shows an authenticator key, it SHALL also show a QR code of its `otpauth:` link, drawn by Stube into the page, dark on light with a quiet zone, with a copy button for the key. The code's accessible name SHALL NOT contain the key.

#### Scenario: Scan instead of typing

- **WHEN** the page shows a key
- **THEN** the drawn code decodes to the same link as "Open in authenticator app", and a phone shows that link first

### Requirement: CSRF protection for pages

Every state-changing form on the server-rendered pages SHALL require a per-session CSRF token and an `Origin` header equal to the origin of `public_url`.

#### Scenario: Cross-site form post

- **WHEN** a POST to `/consent` arrives with a foreign `Origin`
- **THEN** the response is 403 and no grant is recorded

### Requirement: Step-up for sensitive operations

Changing credentials, creating personal access tokens or app passwords, generating recovery codes, deleting the account, deleting a household and every instance-admin mutation SHALL require a bearer token from a first-party client whose `auth_time` is at most 10 minutes old, per RFC 9470. Otherwise the server answers 401 with problem type `urn:stube:problem:step-up-required`.

#### Scenario: Stale authentication

- **WHEN** a first-party token with `auth_time` 30 minutes ago calls `POST /api/v1/me/tokens`
- **THEN** the response is 401 with `urn:stube:problem:step-up-required` and `WWW-Authenticate: Bearer error="insufficient_user_authentication", max_age=600`

#### Scenario: Third-party client

- **WHEN** a token issued to a dynamically registered client calls `PUT /api/v1/me/password`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Minimal login pages

The server SHALL render these pages without a client-side framework: `/login`, `/login/password`, `/login/recovery`, `/login/federated/{provider}` (+ `/callback`), `/logout`, `/setup`, `/consent`, `/device`, `/invite/{token}`, `/recover/{token}`, `/join` (auto-join offers), `/account/security` and `/account/link/{provider}`. Pages work without JavaScript except the WebAuthn ceremony, send a strict CSP and `frame-ancestors 'none'`.

#### Scenario: Clickjacking defence

- **WHEN** any of these pages is requested
- **THEN** the response carries `Content-Security-Policy` with `frame-ancestors 'none'` and no inline script

#### Scenario: Password fallback without JavaScript

- **WHEN** a browser with JavaScript disabled opens `/login`
- **THEN** it can reach `/login/password` and federated provider buttons

### Requirement: Sign-in pages share one frame

The server-rendered pages SHALL show the Stube house mark over one card with one title and one short sentence. A sign-in page SHALL have at most one main button, with other ways quieter below it. Text SHALL follow the reader's text size. Routes, form fields, autocomplete hints, CSRF values and the content security policy SHALL NOT change.

#### Scenario: Sign-in page with passkeys

- **WHEN** a person opens `/login` where passkeys are available
- **THEN** the passkey button is the only main button

#### Scenario: The browser cannot use a passkey

- **WHEN** scripts are off or the browser has no passkeys
- **THEN** no sentence asks for a passkey and the password way has the main button

#### Scenario: Invitation

- **WHEN** a visitor opens a valid invitation
- **THEN** the page names the household and role, and what happens next in at most three steps

#### Scenario: App approval

- **WHEN** a third-party app asks for read and write access
- **THEN** the page lists what it can view only apart from what it can change and delete, with refusing next to allowing

