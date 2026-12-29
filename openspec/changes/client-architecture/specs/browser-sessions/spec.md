# Spec Delta

## Purpose

Signs browsers in with the backend-for-frontend pattern: the server holds every OAuth token, the browser holds only an HttpOnly session cookie, and same-origin API calls are protected against cross-site request forgery.

## ADDED Requirements

### Requirement: Sign-in uses the built-in OpenID Provider with PKCE

`GET /bff/login` SHALL start an authorization code flow with PKCE S256 for the first-party client `stube-web`, keeping `state`, verifier, nonce and return target only in a sealed, short-lived, single-use cookie. `GET /bff/callback` SHALL accept only a code whose `state` matches that cookie.

#### Scenario: Successful sign-in

- **WHEN** a member opens `/bff/login?return_to=/app/files`, signs in with a passkey and is redirected to `/bff/callback`
- **THEN** the browser receives the session cookie and is redirected to `/app/files`

#### Scenario: State from another browser

- **WHEN** `/bff/callback` is called with a valid code and a `state` for which the browser has no flow cookie
- **THEN** no session is created and an error page offers to try again

#### Scenario: Reused callback

- **WHEN** the same callback URL is opened a second time
- **THEN** no second session is created and an error page offers to try again

### Requirement: The return target stays on this origin

The BFF SHALL accept as return target only a relative path that is `/`, `/app` or under `/app/`, checked after rejecting `//`, backslashes, control characters, `.` and `..` segments and percent-encoded `.`, `/` or `\`, and SHALL use `/` for anything else, including absolute URLs. The redirect SHALL carry the checked string unchanged.

#### Scenario: Open redirect attempt

- **WHEN** `/bff/login?return_to=//evil.example/` completes
- **THEN** the browser is redirected to `/`

#### Scenario: Dot-segments leave the allowed prefix

- **WHEN** `/bff/login?return_to=/app/../../oauth/authorize?client_id=evil&prompt=none` completes
- **THEN** the browser is redirected to `/` and never requests `/oauth/authorize`

#### Scenario: Encoded dot-segments

- **WHEN** the return target is `/app/%2e%2e/oauth/authorize`, `/app/%2E%2E%2Foauth/authorize` or `/app/.%2e/oauth/authorize`
- **THEN** each sign-in ends with a redirect to `/`

#### Scenario: Backslash variant

- **WHEN** the return target is `/app\..\oauth/authorize`
- **THEN** the sign-in ends with a redirect to `/`

#### Scenario: Valid deep link

- **WHEN** the return target is `/app/files/folder/stube:files:folder:<id>?sort=name`
- **THEN** the sign-in ends with a redirect to exactly that path and query

#### Scenario: Handoff uses the same check

- **WHEN** a webview loads `/bff/handoff?return_to=/app/../oauth/authorize` with a valid `Stube-Handoff-Code` header
- **THEN** the session cookie is set and the redirect goes to `/`

### Requirement: Tokens never reach the browser

The server SHALL keep access, refresh and ID tokens of web sessions on the server, store refresh tokens sealed, and give the browser only the `__Host-stube_web` cookie (HttpOnly, Secure, SameSite=Strict, Path=/) holding 256 random bits whose hash alone is stored.

#### Scenario: Inspect the response

- **WHEN** the callback response and every later `/bff` and `/api` response to the browser are inspected
- **THEN** none contains an access, refresh or ID token

#### Scenario: Cookie attributes

- **WHEN** the session cookie is set
- **THEN** it has the `__Host-` prefix and the attributes HttpOnly, Secure, SameSite=Strict and Path=/

### Requirement: The web client is only usable in-process

The client `stube-web` SHALL obtain tokens only through the server's in-process token service; the HTTP token, revocation and introspection endpoints SHALL refuse it.

#### Scenario: Stolen code over HTTP

- **WHEN** someone sends a `stube-web` authorization code to `POST /oauth/token`
- **THEN** the response is 401 with OAuth error `invalid_client` and the code stays unused

### Requirement: The web session cookie authenticates same-origin API calls

A `/api` REST request without an `Authorization` header SHALL be authenticated with the web session's current access token when it carries a valid `__Host-stube_web` cookie, giving the same principal, scopes and checks as a bearer request. `/dav/` and `/mcp` SHALL ignore the cookie.

#### Scenario: Same principal as a bearer token

- **WHEN** a signed-in member calls `GET /api/v1/me/session` from the shell with the cookie
- **THEN** the response is 200 with the member's account, household, role and client `stube-web`

#### Scenario: Cookie on a protocol route

- **WHEN** a request to `/dav/files/` carries only the web session cookie
- **THEN** the response is 401 as for an unauthenticated request

#### Scenario: Bearer wins

- **WHEN** a request carries both the cookie and an `Authorization: Bearer` header for another account
- **THEN** the request acts as the bearer token's principal

#### Scenario: Expired session

- **WHEN** a request carries a cookie whose session passed its idle expiry of 14 days
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and the session row is deleted

### Requirement: Cookie requests are protected against cross-site forgery

For cookie-authenticated requests, the server SHALL ignore the cookie unless `Sec-Fetch-Site` is `same-origin`, or `none` on `GET` and `HEAD`. Unsafe methods SHALL also need a valid `X-Stube-CSRF` header and, without `Sec-Fetch-Site`, a same `Origin`; failures answer 403 `web:csrf-failed`.

#### Scenario: Missing CSRF header

- **WHEN** a same-origin `POST` with the cookie lacks `X-Stube-CSRF`
- **THEN** the response is 403 with problem type `urn:stube:problem:web:csrf-failed` and the handler does not run

#### Scenario: Sibling subdomain

- **WHEN** a page on `other.home.example` sends a `DELETE` to `home.example/api/...` with the cookie
- **THEN** the cookie is ignored and the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Valid request

- **WHEN** the shell sends a same-origin `PUT` with the cookie and the CSRF token from `/bff/session`
- **THEN** the request is processed as the member

### Requirement: The session endpoint describes the browser session

`GET /bff/session` SHALL return the account, bound household, display name, the chosen language (or null), the household role, the granted scopes, CSRF token, the state of the instance-admin sign-in and the idle expiry, or 401 `unauthenticated` without a valid session.

#### Scenario: Signed in

- **WHEN** the shell starts with a valid cookie
- **THEN** `GET /bff/session` answers 200 with the account id, household id and a CSRF token

#### Scenario: Signed out

- **WHEN** the shell starts without a cookie
- **THEN** `GET /bff/session` answers 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: Token refresh is serialised per session

The server SHALL refresh a web session's tokens at most once at a time per session and store the rotated refresh token before using the new access token, so concurrent requests never present a used refresh token.

#### Scenario: Burst after expiry

- **WHEN** 20 requests of one session arrive together just after its access token expired
- **THEN** exactly one refresh happens, all 20 requests succeed, and the refresh family stays valid

#### Scenario: Revoked family

- **WHEN** the member deletes the web session's grant in Settings → Sessions and devices from another device
- **THEN** within 30 s the browser's next API request answers 401 and its session row is deleted at the next refresh attempt

### Requirement: Household switching rebinds the session

`POST /bff/household` SHALL rebind the session to a household the account belongs to through token exchange, answer 200 with the household id, and answer 404 `not-found` for any other household. It SHALL require the CSRF header.

#### Scenario: Switch

- **WHEN** a member of A and B posts B's id
- **THEN** the response is 200 and later API calls act in B

#### Scenario: Foreign household

- **WHEN** the member posts the id of a household it does not belong to
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the session stays bound to A

#### Scenario: Retried switch

- **WHEN** the same switch to B is sent again with the same `Idempotency-Key`
- **THEN** the response repeats 200 with B and no second token exchange happens

### Requirement: Step-up and instance-admin sign-in keep the desktop

A `step-up-required` problem, an admin request without an instance-admin sign-in, or a missing module scope SHALL make the shell offer re-authentication in a popup (`max_age=0` for step-up and admin) and retry the original request once after success; without a popup it SHALL redirect. The shell SHALL wait for the popup until it answers or the person cancels.

#### Scenario: Step-up for an app password

- **WHEN** a member whose sign-in is 30 minutes old creates an app password and confirms in the popup with a passkey
- **THEN** the request is retried, the app password is shown, and the open windows were never reloaded

#### Scenario: Back at the desktop before the sign-in is finished

- **WHEN** the person returns to the shell's window while a sign-in popup that looks closed has not answered
- **THEN** a dialog says that Stube is waiting and offers Cancel; a success that arrives later still retries the request, and Cancel leaves it refused

#### Scenario: Admin family by path

- **WHEN** an instance admin with an instance-admin sign-in calls `GET /api/v1/admin/accounts` from the shell
- **THEN** the gateway authenticates the request with the admin token family, while `GET /api/v1/household` uses the household family

#### Scenario: Member without the flag

- **WHEN** an account without the instance-admin flag completes the admin sign-in popup and calls `GET /api/v1/admin/accounts`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Sign-out ends every part of the session

`POST /bff/logout` SHALL revoke the session's token families, end the identity browser login session, delete the session and clear the cookie, answering 204; without a valid session it SHALL also answer 204. It SHALL require the CSRF header when a session exists.

#### Scenario: Sign out

- **WHEN** a member signs out from the account menu
- **THEN** the response is 204, later API calls answer 401, and the next sign-in asks for credentials again

#### Scenario: Retried sign-out

- **WHEN** the sign-out request is sent again after it succeeded
- **THEN** the response is 204 and nothing else changes

### Requirement: The shell document has strict security headers

The shell document SHALL be served with a Content Security Policy that allows scripts only from the same origin plus the hash of its import map, no framing, no plugins and no remote connections, together with `Cross-Origin-Opener-Policy: same-origin` and `Referrer-Policy: same-origin`.

#### Scenario: Injected inline script

- **WHEN** an inline script other than the import map is inserted into the shell document
- **THEN** the browser refuses to run it

#### Scenario: Framing

- **WHEN** another site embeds the shell in an iframe
- **THEN** the browser refuses to render it

### Requirement: The mobile app hands its session to a webview

`POST /bff/handoff` SHALL accept only a bearer token of client `stube-app` with `core:read` and return a single-use code valid for at most 60 s, stored hashed and bound to the account, household, the token's `sid` and when that token was answered. `GET /bff/handoff` SHALL redeem it once into a new linked `stube-web` family, set the session cookie and redirect only to a validated same-origin path.

#### Scenario: Webview signs in

- **WHEN** the General app posts its access token to `/bff/handoff` and loads `/bff/handoff?return_to=/bff/handoff/done` in its webview within 60 s with the code in `Stube-Handoff-Code`
- **THEN** the webview receives `__Host-stube_web`, is redirected to `/bff/handoff/done`, and its same-origin `fetch` calls to `/api` succeed

#### Scenario: Web client token

- **WHEN** a token issued to `stube-web` or to a third-party client calls `POST /bff/handoff`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no code is created

#### Scenario: No bearer token

- **WHEN** `POST /bff/handoff` arrives without an `Authorization` header
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Code used twice

- **WHEN** the same code is loaded a second time
- **THEN** an expired-link page is shown and no cookie is set

#### Scenario: Token discarded by a refresh retry

- **WHEN** the app's refresh was retried after a lost reply and a code asked for with an access token from before the retry is loaded
- **THEN** an expired-link page is shown and no cookie is set

#### Scenario: Retried code request

- **WHEN** the app retries `POST /bff/handoff` with the same `Idempotency-Key`
- **THEN** a second code is returned, the first expires unused after 60 s, and neither shares a refresh token with the app

### Requirement: Only the app's own request redeems a handoff code

`GET /bff/handoff` SHALL redeem a code only when it arrives in exactly one `Stube-Handoff-Code` request header, which a link, bookmark, address-bar or OS-opened navigation cannot carry, and never from the query. A request without that proof, with a duplicated or malformed header, or with `Sec-Fetch-Site` other than `none` or absent (or repeated) SHALL spend no code, change no session and set no cookie.

#### Scenario: Link from another site

- **WHEN** a page on another site links to `/bff/handoff?code=<valid code>`, or a script there sends the code in the header
- **THEN** the request with `Sec-Fetch-Site: cross-site`, `same-site` or `same-origin` sets no cookie and the code stays unused

#### Scenario: Link someone opens by hand

- **WHEN** a person opens `/bff/handoff?code=<valid code>` from a bookmark, the address bar or a link another app hands to the browser, so that `Sec-Fetch-Site` is `none` or absent and no `Stube-Handoff-Code` header is present
- **THEN** the expired-link page is shown, no cookie is set, the person's own web session stays signed in and the code stays unused

#### Scenario: Code in the query is no proof

- **WHEN** the webview sends a valid `Stube-Handoff-Code` header and also a `code` query parameter
- **THEN** the expired-link page is shown, nothing is set and the code stays unused

#### Scenario: Malformed or repeated proof

- **WHEN** the header appears twice, is empty, is longer than 128 characters or has characters outside base64url, or `Sec-Fetch-Site` appears twice
- **THEN** the expired-link page is shown, nothing is set and no code is spent

#### Scenario: Refusal keeps the current session

- **WHEN** a webview with a web session sends a handoff request that is refused for any of those reasons, or presents an unknown, used or expired code
- **THEN** its `__Host-stube_web` session, family and cookie are unchanged, and only a request that redeems a code replaces the session

#### Scenario: Cross-origin preflight

- **WHEN** a page on another origin sends an `OPTIONS` preflight to `/bff/handoff` asking to send `Stube-Handoff-Code`
- **THEN** the answer carries no `Access-Control-Allow-*` header, so the browser never sends the real request

### Requirement: Handed-off sessions end with the app session

The web session created by a handoff SHALL use its own refresh family linked to the app's family, never the app's refresh token, and revoking the app's family SHALL end the web session.

#### Scenario: App signs out

- **WHEN** the member signs out of the General app
- **THEN** the webview's next API call after its access token's sid check answers 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Concurrent refreshes

- **WHEN** the app and the webview session refresh their tokens at the same moment
- **THEN** both refreshes succeed because they use different refresh families
