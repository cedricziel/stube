# Spec Delta: oidc-provider

## Purpose

Makes Stube an OAuth 2.1 authorization server and OpenID Provider for its own apps, MCP clients, third-party clients and service accounts: client registration, grants, consent, discovery metadata and signing keys.

## ADDED Requirements

### Requirement: Discovery metadata

The server SHALL publish RFC 8414 metadata at `/.well-known/oauth-authorization-server` and OpenID Connect Discovery metadata at `/.well-known/openid-configuration`, with `issuer` equal to `public_url` (no trailing slash), all endpoint URLs, `code_challenge_methods_supported: ["S256"]`, the supported grant types, `client_id_metadata_document_supported: true`, `id_token_signing_alg_values_supported: ["RS256", "EdDSA"]` and `prompt_values_supported: ["none", "login", "consent"]`.

#### Scenario: Fetch metadata

- **WHEN** a client calls `GET /.well-known/openid-configuration`
- **THEN** the response is 200 JSON whose `issuer` equals `public_url` and whose `grant_types_supported` lists `authorization_code`, `refresh_token`, `urn:ietf:params:oauth:grant-type:device_code`, `urn:ietf:params:oauth:grant-type:token-exchange` and `client_credentials` and omits `implicit` and `password`

### Requirement: Discovery links and resource metadata

Identity SHALL serve RFC 9728 Protected Resource Metadata for the core API at `/.well-known/oauth-protected-resource/api` (RFC 9728 §3.1; `resource` = `<public_url>/api`, `authorization_servers` = [`public_url`], `scopes_supported`, `bearer_methods_supported: ["header"]`), and SHALL add `links` entries `oauth-authorization-server` and `openid-configuration` to `/.well-known/stube`.

#### Scenario: Resource metadata for /api

- **WHEN** a client calls `GET /.well-known/oauth-protected-resource/api`
- **THEN** the response is 200 JSON with `resource` = `<public_url>/api` and `authorization_servers` = [`public_url`]

#### Scenario: Discovery links

- **WHEN** a client calls `GET /.well-known/stube`
- **THEN** its `links` contain the URLs of `/.well-known/oauth-authorization-server` and `/.well-known/openid-configuration`

### Requirement: JWKS with key rotation

The server SHALL sign access tokens with Ed25519 keys (`EdDSA`) and ID tokens with RSA 2048 keys (`RS256`, or `EdDSA` when the client registered `id_token_signed_response_alg: EdDSA`), and publish all public keys at `/oauth/jwks.json`. Each key type rotates every 30 days: the next key is published 24 hours before it signs, and a retired key stays published for 24 hours after its last signature. Every JWT carries its key's `kid`.

#### Scenario: Next key pre-published

- **WHEN** a rotation is scheduled
- **THEN** `/oauth/jwks.json` lists the next key at least 24 hours before any token carries its `kid`

#### Scenario: Only one pending key

- **WHEN** the rotation check runs hourly for a day while a next key is already pending
- **THEN** exactly one pending key per key type exists

#### Scenario: Retired key still verifies

- **WHEN** a token signed 5 minutes before rotation is verified after rotation
- **THEN** its `kid` is still in `/oauth/jwks.json` and verification succeeds

#### Scenario: RS256 ID token

- **WHEN** a client that registered no `id_token_signed_response_alg` receives an ID token
- **THEN** its header has `alg: RS256` and a `kid` of an RSA key in the JWKS

### Requirement: Preregistered first-party clients

The server SHALL preregister the public client `stube-app` (Flutter apps) with one private-use redirect per app, the claimed `https` redirects of installed builds and the scheme of early desktop builds (no loopback). It SHALL preregister `stube-cli` with no redirects and no grants. `stube-app` SHALL never get a code without the person signing in or confirming a "Continue as <name>" page (RFC 8252 §8.6). First-party clients cannot be deleted.

#### Scenario: First-party login

- **WHEN** a signed-in member authorizes `stube-app` for their only household
- **THEN** a "Continue as <name>" page without a scope list is shown, and the code is issued after the person continues

#### Scenario: Use another account

- **WHEN** a signed-in person chooses "Use another account" on the "Continue as" or consent page
- **THEN** that browser session ends as at sign-out and the sign-in page opens with the same authorization request, its parameters unchanged, to return to; the return address is the server's own, never one the form names; after another account signs in, the page is shown for that account

#### Scenario: Silent first-party request

- **WHEN** `stube-app` sends `prompt=none` with an existing session
- **THEN** the redirect carries `error=interaction_required`

#### Scenario: Loopback redirect for stube-app

- **WHEN** an authorization request for `stube-app` uses `http://127.0.0.1:5000/callback`
- **THEN** the server renders an error page and does not redirect

#### Scenario: Per-app redirects

- **WHEN** the registry is read after seeding
- **THEN** `stube-app` has the claimed `https` redirects `/oauth/app-callback`, `/oauth/app-callback/photos` and `/oauth/app-callback/general` on `stube.58lab.org`, the private-use redirects `dev.stube.photos.auth:/oauth/callback`, `dev.stube.general.auth:/oauth/callback` and `dev.stube.app:/oauth/callback`, and no other; `dev.stube.general:` is not a redirect, and a trailing slash never matches

### Requirement: Instance administration only on the instance's own origin

`instance:admin` SHALL be issued only to a first-party client whose redirect URI is on the issuing instance's own `server.public_url` origin, and never to `stube-app` on any redirect, because the issuing instance controls neither the shared app-link host's association files nor private-use schemes. A `stube-app` request for `instance:admin` SHALL fail with `invalid_scope`.

#### Scenario: Admin scope from the mobile app on the private-use redirect

- **WHEN** an instance admin's browser receives an authorization request for `stube-app` with `redirect_uri=dev.stube.app:/oauth/callback` and scope `instance:admin`
- **THEN** the redirect carries `error=invalid_scope`, no code is issued and no "Continue as" page is shown

#### Scenario: Admin scope from the mobile app on the claimed https redirect

- **WHEN** an instance admin's browser receives an authorization request for `stube-app` with `redirect_uri=https://stube.58lab.org/oauth/app-callback` and scope `instance:admin`
- **THEN** the redirect carries `error=invalid_scope` and no code is issued

#### Scenario: Admin scope through the web desktop

- **WHEN** an instance admin authorizes the web desktop's first-party client, whose redirect is on the instance's `public_url`, with scope `instance:admin` and `max_age=0`
- **THEN** after re-authentication a confirmation page names `instance:admin`, and the code is issued only after the person confirms it

### Requirement: Dynamic client registration

`POST /oauth/register` SHALL accept RFC 7591 registrations without an initial access token for `authorization_code` and `refresh_token` grants. Registered clients are marked unverified. `device_code`, `client_credentials` and `token-exchange` grants, `jwks_uri` and unknown `token_endpoint_auth_method` values SHALL be rejected. Registration is limited to 10 per IP per hour.

#### Scenario: MCP client registers

- **WHEN** a client posts `{"client_name":"Assistant","redirect_uris":["http://127.0.0.1:33418/cb"],"token_endpoint_auth_method":"none"}`
- **THEN** the response is 201 with a new `client_id` and no secret

#### Scenario: Request for client credentials

- **WHEN** a registration requests `grant_types: ["client_credentials"]`
- **THEN** the response is 400 with OAuth error `invalid_client_metadata`

#### Scenario: Registered client exchanges its own token

- **WHEN** a registered client presents its own refresh token to the token endpoint with the token-exchange grant
- **THEN** the exchange is processed, although the client could not register that grant

#### Scenario: Registration flood

- **WHEN** one IP sends an eleventh registration within an hour
- **THEN** the response is 429 with problem type `urn:stube:problem:rate-limited`

### Requirement: Redirect URI rules

Registered redirect URIs SHALL be `https` URLs, private-use scheme URIs in reverse-domain form, or `http` loopback URIs on `127.0.0.1`, `[::1]` or `localhost`, without fragments. At authorization the `redirect_uri` SHALL match a registered value by exact string comparison, except that the port of a loopback URI MAY differ (RFC 8252 §7.3).

#### Scenario: Exact match required

- **WHEN** a client registered `https://app.example/cb` sends `redirect_uri=https://app.example/cb/`
- **THEN** the server shows an error page and does not redirect

#### Scenario: Loopback port differs

- **WHEN** a client registered `http://127.0.0.1/cb` sends `http://127.0.0.1:51234/cb`, or registered `http://localhost/cb` and sends `http://localhost:51234/cb`
- **THEN** the request proceeds

#### Scenario: Plain http rejected at registration

- **WHEN** a registration contains `http://app.example/cb`
- **THEN** the response is 400 with OAuth error `invalid_redirect_uri`

### Requirement: Client ID Metadata Documents

When `client_id` is an `https` URL, the server SHALL fetch it as a Client ID Metadata Document and accept it only if its `client_id` equals the URL. Fetches SHALL bypass proxies, use port 443, no redirects, a 5 s timeout and a 5 KB limit, refuse non-global addresses (including 0/8, 100.64/10, IPv4-mapped and NAT64 forms), and be limited to 20 per IP per hour. Documents are cached 5 minutes to 24 hours; at most 1000 are stored, least recently used evicted.

#### Scenario: Valid document

- **WHEN** `client_id=https://tool.example/client.json` serves a document with matching `client_id` and redirect URIs
- **THEN** the authorization request proceeds to consent labelled with the document's `client_name` and the redirect host

#### Scenario: SSRF attempt

- **WHEN** the `client_id` host resolves to `10.0.0.5`
- **THEN** the server shows an `invalid_client` error page without sending a request to that address

#### Scenario: Mismatched client_id

- **WHEN** the fetched document's `client_id` differs from the URL
- **THEN** the request fails with `invalid_client`

### Requirement: Grants in a metadata document

Grants in a Client ID Metadata Document that the server does not offer SHALL be left out of the stored client.

#### Scenario: Document lists a grant Stube does not offer

- **WHEN** a document lists `authorization_code`, `refresh_token` and `urn:ietf:params:oauth:grant-type:jwt-bearer`
- **THEN** the authorization request proceeds and the client is stored with `authorization_code` and `refresh_token` only

### Requirement: Authorization code flow with PKCE

`/oauth/authorize` SHALL require `response_type=code`, a registered `redirect_uri`, `code_challenge` with `code_challenge_method=S256`, and SHALL reject `plain` or missing challenges. Codes are single-use, valid 60 seconds and bound to client, redirect URI, challenge, account, household, resource, scopes and nonce. Responses include `iss` (RFC 9207).

#### Scenario: Successful code exchange

- **WHEN** a client exchanges a fresh code with the matching `code_verifier` and `redirect_uri`
- **THEN** the token endpoint returns an access token, and a refresh token when allowed

#### Scenario: Missing PKCE

- **WHEN** an authorization request has no `code_challenge` or uses `plain`
- **THEN** the redirect carries `error=invalid_request` and no code

#### Scenario: Wrong verifier

- **WHEN** the `code_verifier` does not hash to the stored challenge
- **THEN** the token endpoint returns 400 with OAuth error `invalid_grant`

#### Scenario: Code replay

- **WHEN** a code that was already exchanged is presented again
- **THEN** the response is 400 `invalid_grant` and the family created from that code is revoked, so its access tokens are rejected through their `sid`

### Requirement: Household selection at authorization

The authorization request SHALL bind the grant to exactly one household: the `household` parameter if given, otherwise the only membership, otherwise the household chosen on the consent page. The account must hold an active membership in an active household. A request whose scope includes `instance:admin` binds no household. A household refusal SHALL redirect with `error=access_denied`, except after interactive sign-in without `prompt=none`, when a 403 page SHALL link to that redirect.

#### Scenario: Member of two households

- **WHEN** an account in households A and B authorizes a client without `household`
- **THEN** the consent page asks which household and the code is bound to the chosen one

#### Scenario: Requested household without membership

- **WHEN** an already signed-in account requests a `household` it is not a member of
- **THEN** the redirect carries `error=access_denied`

#### Scenario: Refusal after interactive sign-in

- **WHEN** an account with no active household membership finishes interactive sign-in for a validated authorization request without `prompt=none`
- **THEN** Stube answers 403 with its default CSP and one link to the validated redirect URI carrying `error=access_denied`, the original `state` and `iss`, with no `code` in the link and no stored code

#### Scenario: Named household refusal after interactive sign-in

- **WHEN** an account finishes interactive sign-in for a request naming a `household` it is not a member of
- **THEN** Stube answers 403 with the same one link to the validated redirect URI carrying `error=access_denied`, `state` and `iss`, and stores no code

#### Scenario: Household refusal without sign-in return

- **WHEN** an already signed-in account with no active household membership requests authorization without a `stube_login` parameter
- **THEN** the client is redirected with `error=access_denied`, `state` and `iss`, and no code is issued

#### Scenario: Household refusal with prompt=none

- **WHEN** an already signed-in account with no active household membership sends `prompt=none`, even with a forged `stube_login` parameter
- **THEN** the client is redirected with `error=access_denied`, `state` and `iss`, and no code is issued

#### Scenario: Instance-admin authorization

- **WHEN** an instance admin authorizes the web desktop's first-party client with scope `instance:admin`
- **THEN** the issued access token has no `hh` claim and its scope contains only `instance:admin` and requested OpenID scopes

### Requirement: Resource indicators

Authorization and token requests SHALL accept an RFC 8707 `resource` of `<public_url>/api` or `<public_url>/mcp`, defaulting to `<public_url>/api`. The issued access token's `aud` equals that resource. Any other value fails with `invalid_target`.

#### Scenario: MCP resource

- **WHEN** a client requests `resource=<public_url>/mcp`
- **THEN** the access token's `aud` is `<public_url>/mcp`

#### Scenario: Unknown resource

- **WHEN** a client requests `resource=https://other.example/`
- **THEN** the token endpoint returns 400 with OAuth error `invalid_target`

### Requirement: Prompt and max_age

`/oauth/authorize` SHALL honour `prompt=none` (no UI; `login_required`, `consent_required` or `interaction_required` when needed), `prompt=login` and `max_age` (re-authenticate when the session's `auth_time` is older, producing a fresh `auth_time` in the tokens) and `prompt=consent`.

#### Scenario: Step-up through max_age

- **WHEN** `stube-app` sends `max_age=0` with a session authenticated an hour ago
- **THEN** the person must authenticate again and the resulting tokens carry the new `auth_time`

#### Scenario: prompt=none without session

- **WHEN** a third-party client sends `prompt=none` and the browser has no session
- **THEN** the redirect carries `error=login_required`

### Requirement: Consent

For non-first-party clients the server SHALL show a consent page naming the client, its redirect host, whether it is unverified, the account, the household and what each scope allows, and record a grant per (account, client, household, resource). Later requests within the grant skip consent unless `prompt=consent` or the parsed query carries `stube_login`, valid or not; `prompt=none` still answers silently. Extension sections render for each applicable `ConsentExtension`.

#### Scenario: Saved approval after a fresh interactive sign-in

- **WHEN** a third-party client has a saved `/api` grant for the account and household, and a fresh browser signs in interactively for a new authorization request
- **THEN** the consent page is shown again with `form-action` allowing the origin of the validated redirect (or its private-use scheme), no code is issued before Allow, and allowing redirects to the validated redirect URI with `code`, `state` and `iss`

#### Scenario: Sign-in marker expired before the person finishes

- **WHEN** a third-party client has a saved `/api` grant, a fresh browser starts authorization, waits past the sign-in marker's ten-minute lifetime, and then finishes password and TOTP sign-in
- **THEN** the consent page is still shown with `form-action` allowing the origin of the validated redirect (or its private-use scheme), no code is issued before Allow, and allowing redirects to the validated redirect URI with `code`, `state` and `iss`

#### Scenario: Silent prompt=none with a saved grant

- **WHEN** a signed-in third-party client with a saved `/api` grant sends `prompt=none`, even with an expired or unsigned `stube_login` parameter
- **THEN** consent is skipped and the redirect carries `code`, `state` and `iss` without a page

#### Scenario: Saved approval with an already signed-in session

- **WHEN** the same signed-in browser session requests within the saved grant without a new sign-in
- **THEN** consent is skipped and the client redirect to the validated redirect URI carries `code`, `state` and `iss`

#### Scenario: Deny after a fresh interactive sign-in

- **WHEN** the person clicks Deny on the consent page shown after a fresh interactive sign-in
- **THEN** the client is redirected with `error=access_denied`, `state` and `iss`, and no code is issued

#### Scenario: Deny consent

- **WHEN** the person clicks "Deny"
- **THEN** the client is redirected with `error=access_denied` and no grant is stored

#### Scenario: Scope beyond grant

- **WHEN** a client with a `files:read` grant requests `files:write`
- **THEN** the consent page is shown again listing `files:write`

#### Scenario: No unattended-writes claim

- **WHEN** a person consents to an MCP client requesting `files:write`
- **THEN** the issued access token carries no claim about unattended writes

### Requirement: Consent tells reading from changing

The consent page SHALL say per area (the core or a module) that the client can see it for a read scope, and that it can see and change it for a write scope.

#### Scenario: Read and write scopes are told apart

- **WHEN** a client requests `files:read photos:read photos:write`
- **THEN** the page says "See your files" and "See and change your photos", each once

### Requirement: Consent grants are bound to their resource

A consent grant SHALL record the resource it was given for (`api` or `mcp`) and SHALL authorize only that resource: authorize and token exchange read the grant of the audience being issued, and independent grants for the two resources coexist. A grant recorded before the resource was kept SHALL be retained, SHALL authorize neither resource and SHALL require fresh consent.

#### Scenario: MCP approval does not authorize API

- **WHEN** a person consented to a third-party client for `/mcp` and the client then requests `/api` with the same scopes
- **THEN** the consent page is shown and no code is issued until the person approves

#### Scenario: API grant does not authorize MCP

- **WHEN** a person consented to a third-party client for `/api` and the client then requests `/mcp`
- **THEN** the consent page is shown with the extension sections

#### Scenario: Independent grants coexist

- **WHEN** a person approves the same client for `/api` and for `/mcp`
- **THEN** both grants are stored and each covers only its own resource

#### Scenario: Legacy grant

- **WHEN** a grant recorded before the resource was kept exists for the client and household
- **THEN** it is retained, an `/api` or `/mcp` authorize request shows the consent page, and an exchange answers `consent_required`

#### Scenario: Cross-resource exchange

- **WHEN** a client holding only an `/api` grant exchanges an `/mcp` token, or holding only an `/mcp` grant exchanges an `/api` token
- **THEN** the response is 400 with error `invalid_grant` and error_description `consent_required`

### Requirement: MCP consent extension

For `resource=<public_url>/mcp` the consent step SHALL call `needs_consent(account, client, household)` on every `ConsentExtension` that applies; when any returns true, consent SHALL NOT be skipped for any client, including first-party. The page renders each extension's `sections`; the consent grant and every `on_granted` call are recorded in one `HouseholdTx` of the bound household.

#### Scenario: MCP sections rendered

- **WHEN** a person authorizes an MCP client for `/mcp`
- **THEN** the consent page shows the extension's tool section and choices, and approving records the grant and the extension's approval in one transaction

#### Scenario: Approval missing

- **WHEN** a client with an existing grant requests `/mcp` and `needs_consent` returns true (no active approval, or the tools behind the scopes changed)
- **THEN** the consent page is shown again

#### Scenario: Grant rolled back

- **WHEN** `on_granted` fails
- **THEN** no grant is stored and the client is redirected with `error=server_error`

### Requirement: Scope rules

Requested scopes SHALL be limited to `openid`, `profile`, `email`, `offline_access`, `core:read`, `core:write`, `core:admin`, `instance:admin` and `<module>:read` / `<module>:write` for enabled modules. `core:admin` (household administration) is granted only to owners and admins of the bound household. `instance:admin` is granted only to instance admins, only for first-party clients and `/api`, only on the instance's origin, never with household scopes. Unknown scopes fail with `invalid_scope`.

#### Scenario: Only uploads

- **WHEN** a client asks for `core:upload` instead of `core:write`
- **THEN** the grant carries it, and the token may upload content and attach it but not change the household, shares, tokens or sign-ins
- **AND** the consent page says that the client may upload content to the household

#### Scenario: Member asks for core:admin

- **WHEN** a `member` authorizes with scope `core:admin`
- **THEN** the issued token's `scope` omits `core:admin`

#### Scenario: Third-party client asks for instance:admin

- **WHEN** a dynamically registered client requests `instance:admin` for an instance admin
- **THEN** the redirect carries `error=invalid_scope` and nothing is issued

#### Scenario: Unknown scope

- **WHEN** a client requests scope `photos:read` and the Photos module is not enabled
- **THEN** the response is `invalid_scope`

### Requirement: Explicit confirmation of admin scopes

Where a first-party client skips the scope list, the "Continue as" page SHALL name `instance:admin` and `core:admin` explicitly when either would be issued, and SHALL issue neither unless the person confirms that page.

#### Scenario: Continue as with core:admin

- **WHEN** a household owner authorizes `stube-app` with scope `core:admin`
- **THEN** the "Continue as" page states that the app gets household administration rights, and `core:admin` is issued only after the person confirms

#### Scenario: Denied admin confirmation

- **WHEN** the person presses "Cancel" on a "Continue as" page that names `core:admin`
- **THEN** the redirect carries `error=access_denied` and nothing is issued

### Requirement: ID tokens and UserInfo

When `openid` is granted the token response SHALL include an ID token (RS256 unless the client chose EdDSA, 10 min, `aud` = client ID) with `iss`, `sub` (account global ID), `auth_time`, `nonce`, `amr`, `sid`, and `name`, `preferred_username`, `email`, `email_verified` per granted scopes. `/oauth/userinfo` returns `sub` and the same profile and email claims for a valid access token, and `household_name` for a device with `profile`.

#### Scenario: Nonce echoed

- **WHEN** the authorization request carried `nonce=abc`
- **THEN** the ID token's `nonce` is `abc`

#### Scenario: UserInfo without token

- **WHEN** `/oauth/userinfo` is called without a valid access token
- **THEN** the response is 401 with `WWW-Authenticate: Bearer error="invalid_token"`

### Requirement: Refresh token rotation and reuse detection

Each refresh SHALL atomically return a new refresh token and invalidate the presented one; at most one refresh token of a family is live at any time. Presenting an already-rotated token SHALL revoke the family, including its access tokens via their `sid`, and return `invalid_grant`, except for the retry after a lost reply (next requirement). Refresh tokens expire after 30 days unused or 90 days from the original authorization; third-party clients get them only with `offline_access`.

#### Scenario: Normal rotation

- **WHEN** a client presents its current refresh token
- **THEN** it receives a new access token and a new refresh token and the old refresh token is invalid

#### Scenario: Concurrent refresh

- **WHEN** two requests present the same current refresh token at the same moment
- **THEN** they are handled one after the other, the second as a retry after a lost reply, and exactly one of the two new refresh tokens is live

#### Scenario: Reuse of a rotated token

- **WHEN** a rotated refresh token is presented again and the retry rules do not allow it
- **THEN** the response is 400 `invalid_grant`, the newest refresh token of that family stops working, and access tokens with that family's `sid` are rejected within 30 seconds

#### Scenario: Refresh by another client

- **WHEN** client B presents a refresh token issued to client A
- **THEN** the response is 400 `invalid_grant` and A's token stays valid

#### Scenario: Membership removed

- **WHEN** the account was removed from the bound household before the refresh
- **THEN** the response is 400 `invalid_grant` and the family is revoked

### Requirement: Retry after a lost refresh reply

The `refresh_token` grant SHALL accept a rotated refresh token again, from the client it was issued to and under every check of a normal refresh, only when a refresh rotated it less than 60 seconds ago, its successor was never used for a refresh or an exchange, and it was retried fewer than 3 times. A retry SHALL issue a new successor in the same family and invalidate the earlier one. Any other use of a rotated token, and any use of the earlier successor, is reuse and revokes the family.

#### Scenario: Reply lost, then retried

- **WHEN** the server rotated a refresh token, the reply never arrived, and the client presents the same token 45 seconds later
- **THEN** it receives a new access token and a new refresh token of the same family, and that refresh token works

#### Scenario: Retry that waits too long

- **WHEN** a retry arrives 59 seconds after the rotation and waits for the database until more than 60 seconds have passed
- **THEN** the response is 400 `invalid_grant` and the family is revoked

#### Scenario: Retry too late

- **WHEN** the rotated token comes back 60 seconds or more after its rotation, whether or not it was retried before
- **THEN** the response is 400 `invalid_grant` and the family is revoked

#### Scenario: Successor already used

- **WHEN** the rotated token comes back after its successor was refreshed or exchanged
- **THEN** the response is 400 `invalid_grant` and the family is revoked

#### Scenario: Both tokens turn up

- **WHEN** the rotated token was retried and the earlier successor is then presented, for a refresh or an exchange
- **THEN** the response is 400 `invalid_grant` and the family is revoked, the newest refresh token included

#### Scenario: Too many retries

- **WHEN** the rotated token is presented for a fourth retry within the 60 seconds
- **THEN** the response is 400 `invalid_grant` and the family is revoked

#### Scenario: Parallel retries

- **WHEN** several requests present the same rotated token at the same moment
- **THEN** exactly one refresh token of the family is live afterwards

#### Scenario: Retry by another client

- **WHEN** client B presents client A's rotated token within the 60 seconds
- **THEN** the response is 400 `invalid_grant` and A can still retry

#### Scenario: Signed out or removed before the retry

- **WHEN** the family was revoked, or the member was signed out or removed, before the retry
- **THEN** the response is 400 `invalid_grant` and no token of the family works

### Requirement: Refresh retry for every client

The retry after a lost reply SHALL apply to every client that gets refresh tokens, third-party and MCP clients included, with the same limits.

#### Scenario: MCP client loses a reply

- **WHEN** an MCP client presents its rotated refresh token again within the 60 seconds, because the reply was lost
- **THEN** it receives new tokens of the same family

#### Scenario: MCP client after a completed refresh

- **WHEN** an MCP client refreshes, uses the new refresh token, and then presents the first one again
- **THEN** the response is 400 `invalid_grant` and the family is revoked

### Requirement: Refresh after the server clock was set back

When the server clock was set back, so that the rotation or the last retry lies more than 3 seconds ahead of it, a refresh or exchange SHALL NOT issue tokens. Up to 10 minutes ahead it SHALL answer 503 `temporarily_unavailable` and change nothing, so the client can ask again with the same token. Further ahead it SHALL answer 400 `invalid_grant`.

#### Scenario: Clock set back a little

- **WHEN** a refresh was retried, the server clock is then set back 10 seconds, and the client refreshes
- **THEN** the response is 503, nothing is spent or revoked, and the same token works once the clock has caught up

#### Scenario: Clock set back an hour

- **WHEN** a refresh was retried, the server clock is then set back an hour, and the client refreshes
- **THEN** the response is 400 `invalid_grant`, and no access token that lives longer than 603 seconds was issued

### Requirement: Limits and effects of a refresh retry

A retry SHALL NOT restart the 60 seconds, extend the family's absolute expiry, or store or return an earlier token in clear text. Access tokens of the family issued before the retry, and web sessions handed over from the family since the rotation, SHALL stop working at once, also when they were issued in the same second as the retry. A handoff code asked for with such an access token SHALL NOT be redeemed. A token that a token exchange spent SHALL NOT be retried.

#### Scenario: Access from the discarded reply

- **WHEN** an access token of the earlier successor, or a handoff code or web session begun with it, is used after the retry
- **THEN** it is refused

#### Scenario: Rotation and retry in the same second

- **WHEN** a refresh and its retry are answered within the same second, and the access token of the first answer is then used, exchanged or handed off, at once or minutes later
- **THEN** it is refused, and the access token of the retry works

#### Scenario: Handoff code made while the retry waits

- **WHEN** a retry waits for the database, a handoff code is made meanwhile with the access token of the earlier successor, and the code is redeemed after the retry
- **THEN** no web session begins

#### Scenario: Token spent by a household switch

- **WHEN** an app switched household with a refresh token and presents that token again, within 60 seconds too
- **THEN** the response is 400 `invalid_grant` and the family is revoked

#### Scenario: Family ends during the window

- **WHEN** a retry was accepted and the family then reaches its absolute expiry
- **THEN** neither the retried token nor its new successor is accepted

### Requirement: Dates of tokens from a refresh retry

The access token of a retry SHALL expire at least one second after every earlier access token of its family, so it can live up to 3 seconds longer than the usual 10 minutes. The `iat` of a token SHALL NOT be ahead of the server's clock. A retry whose access token would need to live longer than that SHALL count as reuse.

#### Scenario: Three retries within a second

- **WHEN** a rotation and its three retries are answered within the same second
- **THEN** only the access token of the last retry works, and its `iat` is the time it was issued

#### Scenario: Many rotations and retries within a second

- **WHEN** refreshes and retries follow each other so fast that a retry's access token would need to live more than 3 seconds longer
- **THEN** the response is 400 `invalid_grant` and the family is revoked

### Requirement: Device authorization grant

`POST /oauth/device_authorization` (RFC 8628) SHALL issue a first-party client a device code and a user code of 8 characters from `BCDFGHJKLMNPQRSTVWXZ` shown as `XXXX-XXXX`, valid 10 minutes, with polling interval 5 s. The server SHALL preregister the public client `stube-tv` (the TV app) for it, with the `device_code` and `refresh_token` grants and no redirect. Other clients get `unauthorized_client`.

#### Scenario: TV app signs in

- **WHEN** a person enters the user code at `/device` and approves
- **THEN** the next poll returns access and refresh tokens bound to the chosen household

#### Scenario: Another app asks for a code

- **WHEN** a client that is not first-party asks for a device code
- **THEN** the response is 400 with OAuth error `unauthorized_client`

### Requirement: Device request limits

A device request SHALL ask only for `photos:read` and `music:read` at `<public_url>/api`, and beside one of them for `openid` and `profile`; the scope of a module the instance lacks is left out, and any other scope is `invalid_scope`. Requests are limited to 20 per IP within 15 minutes, and expired ones are deleted. The server SHALL store the device code as a hash and the user code as a keyed hash, and SHALL log neither.

#### Scenario: Device asks for more than it may have

- **WHEN** `stube-tv` asks for `photos:write`, `core:admin` or `instance:admin`
- **THEN** the response is 400 with OAuth error `invalid_scope`

#### Scenario: Too many requests

- **WHEN** an address asks for a 21st code within 15 minutes
- **THEN** the response is 429 with problem type `urn:stube:problem:rate-limited`

### Requirement: Device code polling

A device code SHALL work once, also under two simultaneous polls, and only for its client. Polling SHALL answer `authorization_pending`, `slow_down` (each time the interval grows by 5 s), `access_denied` or `expired_token`, and `invalid_grant` for a code that is unknown, used or another client's. Redemption checks the account's standing as a refresh does.

#### Scenario: Polling too fast

- **WHEN** a device polls twice within 5 seconds
- **THEN** the second poll returns `slow_down` and the interval increases by 5 seconds

#### Scenario: Two polls at once

- **WHEN** a device sends two polls at the same time for an approved code
- **THEN** one gets tokens and the other `invalid_grant`

#### Scenario: Access lost before the next poll

- **WHEN** the person signs out on all devices, is signed out of or removed from the household, or their account is disabled after they approved and before the device polls
- **THEN** the poll returns `invalid_grant` and no token is issued

### Requirement: Device approval page

`/device` SHALL let a signed-in person allow or refuse a device's request. A code from the link is only prefilled: the page asks whether it is the code on the TV and looks it up after a press. Before the decision it SHALL show the code, the app's name as untrusted text, what the app gets and the household. Loading a page SHALL change nothing, and posts carry the consent page's CSRF protection. Wrong codes are limited to 10 per session and per IP within 15 minutes.

#### Scenario: Link with a code

- **WHEN** a signed-in person opens `/device?user_code=BCDF-GHJK`
- **THEN** the page shows the code and a button, and the request stays undecided

#### Scenario: User code guessing

- **WHEN** one session or IP enters 10 wrong user codes within 15 minutes
- **THEN** further entries get 429 with problem type `urn:stube:problem:rate-limited`

#### Scenario: Denied on device page

- **WHEN** the person refuses the request on `/device`
- **THEN** the next poll returns `access_denied`

### Requirement: Token exchange for household switching and narrowing

The token endpoint SHALL support RFC 8693 with a Stube access or refresh token as `subject_token`, an optional `household`, `resource` and `scope`. The exchanging client MUST equal the subject token's client. New tokens inherit `sid`, `auth_time` and the family's absolute expiry; a new access token never outlives the subject access token. Exchanging a refresh token rotates it (reuse rules apply) and re-binds its family to the target household. Scopes only shrink.

#### Scenario: Switch household

- **WHEN** a first-party app exchanges its current refresh token with `household=<B>` where the account is a member of B
- **THEN** it receives an access token with `hh` = B and a rotated refresh token of the same family bound to B, and the presented refresh token is invalid

#### Scenario: Exchanged token inherits limits

- **WHEN** an access token expiring in 4 minutes is exchanged for a narrower scope
- **THEN** the new token expires no later than the subject token and carries the same `sid` and `auth_time`

#### Scenario: Other client exchanges

- **WHEN** client B presents client A's access token as `subject_token`
- **THEN** the response is 400 with OAuth error `invalid_grant`

#### Scenario: Revoked session

- **WHEN** the subject token's `sid` has been revoked
- **THEN** the response is 400 with OAuth error `invalid_grant`

#### Scenario: Narrow scope

- **WHEN** an access token with `files:read files:write` is exchanged for `scope=files:read`
- **THEN** the new access token's scope is `files:read`

#### Scenario: Widen scope

- **WHEN** the requested scope exceeds the subject token's scope
- **THEN** the response is 400 with OAuth error `invalid_scope`

#### Scenario: Third-party client without consent for target

- **WHEN** a non-first-party client exchanges into a household for which no consent grant exists
- **THEN** the response is 400 with OAuth error `invalid_grant` and error_description `consent_required`

#### Scenario: Foreign household

- **WHEN** the target household is one the account is not a member of
- **THEN** the response is 400 with OAuth error `invalid_target`

### Requirement: Token exchange scope narrowing

The issued scope SHALL be the requested scope (default: the subject's) intersected with the subject token's scope, minus `core:admin` unless the live role in the target household is `owner` or `admin`. For a non-first-party client it is also intersected with its consent grant for (account, client, target household); a requested scope outside that grant fails with `consent_required`. Re-binding a refresh family SHALL persist the issued scopes and resource on it.

#### Scenario: Grant in the target household is narrower

- **WHEN** a dynamically registered client holding `files:read files:write` for household A exchanges its refresh token with `household=<B>` and no `scope`, and its consent grant for B covers only `files:read`
- **THEN** the response is 400 with OAuth error `invalid_grant` and error_description `consent_required`; with `scope=files:read` it succeeds and the re-bound family stores scope `files:read`

#### Scenario: core:admin dropped for a member

- **WHEN** an owner of A whose role in B is `member` switches a `stube-app` refresh token carrying `core:admin` to B
- **THEN** the issued tokens and the re-bound family omit `core:admin`

#### Scenario: Retried exchange with Idempotency-Key

- **WHEN** a refresh-token exchange is retried with the same `Idempotency-Key` header
- **THEN** the header is ignored and the presented, now rotated refresh token fails with `invalid_grant` under the reuse rules

### Requirement: Token exchange audience binding

The exchanged token's `aud` SHALL equal the subject's resource (for a refresh token, its family's `resource`) unless the consent step already ran for the requested `resource` and household. `resource=<public_url>/mcp` SHALL fail with `consent_required` for every client, first-party included, while any applicable `ConsentExtension::needs_consent` returns true; exchange never calls `on_granted`.

#### Scenario: Audience change to MCP without approval

- **WHEN** `stube-app` or a third-party client exchanges an `/api` token with `resource=<public_url>/mcp` and `needs_consent` returns true for (account, client, household)
- **THEN** the response is 400 with OAuth error `invalid_grant` and error_description `consent_required`, and no `kind=agent` token is issued

#### Scenario: Audience change to MCP after consent

- **WHEN** a client whose authorization consent step already recorded an MCP approval for (account, client, household) exchanges an `/mcp` refresh token for a narrower scope
- **THEN** the new access token has `aud` `<public_url>/mcp` and the narrowed scope

#### Scenario: Exchange keeps the audience

- **WHEN** an exchange names `<public_url>/mcp` for a subject issued for `/api`, or narrows an `/mcp` token after its approval was revoked
- **THEN** the response is 400 with OAuth error `invalid_grant` and error_description `consent_required`; `/mcp` tokens come only from `/oauth/authorize`, where the consent step records the approval

### Requirement: Client credentials for service accounts

Service account clients SHALL authenticate with `client_secret_basic` and receive access tokens (`kind` = `service`) for their single household, with scopes limited to those set at creation. No refresh token is issued.

#### Scenario: Service account token

- **WHEN** a service account client posts `grant_type=client_credentials` with valid credentials
- **THEN** it receives an access token whose `sub` is the service account's global ID and `hh` is its household

#### Scenario: Wrong secret

- **WHEN** the secret is wrong
- **THEN** the response is 401 with OAuth error `invalid_client`

### Requirement: Client authentication methods

The token, revocation and introspection endpoints SHALL support `none` for public clients and `client_secret_basic` for confidential clients. Client secrets are 256-bit random values stored hashed. Ten failed client authentications for one `client_id` within a minute SHALL block that client for one minute.

#### Scenario: Confidential client sends no secret

- **WHEN** a confidential client calls the token endpoint without credentials
- **THEN** the response is 401 with OAuth error `invalid_client`

### Requirement: Protocol error format

The `/oauth/*` endpoints SHALL return errors in the RFC 6749 JSON form (`error`, `error_description`) or as redirect parameters, not as RFC 9457 problems; only rate limiting answers with 429 `urn:stube:problem:rate-limited`. Errors before a redirect URI is validated SHALL render an error page instead of redirecting.

#### Scenario: Unknown client

- **WHEN** `/oauth/authorize` is called with an unknown `client_id`
- **THEN** the server renders an error page with status 400 and does not redirect

### Requirement: Protocol endpoints ignore Idempotency-Key

The `/oauth/*` endpoints SHALL ignore `Idempotency-Key`; replays are handled by single-use codes and refresh rotation instead.

#### Scenario: Retried code exchange with Idempotency-Key

- **WHEN** a token request with a code is sent twice with the same `Idempotency-Key`
- **THEN** the second request is treated as code replay and returns 400 `invalid_grant`

### Requirement: App-link association files

The server SHALL serve `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association` from `[identity.app_links]`. Each `[[identity.app_links.app]]` entry SHALL name one app and its callback path. The Apple file SHALL list each app for its own callback path and publish its ID under `webcredentials`. Only when `deep_links = true` SHALL it also list `/app/*` for the General iOS app. `assetlinks.json` SHALL list every configured package.

#### Scenario: A household opts into Hub links

- **WHEN** `[identity.app_links]` sets `deep_links = true` and an iOS app claims `/oauth/app-callback/general`
- **THEN** only that app gains `/app/*` in the Apple file and the Android file stays unchanged

#### Scenario: No General iOS app to receive links

- **WHEN** `deep_links = true` and no iOS app claims `/oauth/app-callback/general`
- **THEN** configuration loading fails with the missing callback path

#### Scenario: Configured app links

- **WHEN** `[identity.app_links]` names the Android package with one signing fingerprint and the iOS team and bundle ids
- **THEN** `GET /.well-known/assetlinks.json` returns that package and fingerprint with the `delegate_permission/common.handle_all_urls` relation, and `GET /.well-known/apple-app-site-association` lists the app id for the path `/oauth/app-callback`

#### Scenario: Two apps with their own paths on `https://stube.58lab.org/oauth/app-callback/<app>`

- **WHEN** `[identity.app_links]` names the Photos app on `/oauth/app-callback/photos` and the General app on `/oauth/app-callback/general` with `deep_links` absent or false
- **THEN** `assetlinks.json` lists both packages, `apple-app-site-association` lists each app id only for its own path, and both app ids appear under `webcredentials` so `ASWebAuthenticationSession` hands the `https` callback back

#### Scenario: Single-app section from the previous shape

- **WHEN** `[identity.app_links]` names one `[[ios]]` app and no `[[app]]` entry
- **THEN** the section parses and that app is listed for the path `/oauth/app-callback`

#### Scenario: Configuration that cannot disambiguate

- **WHEN** two iOS apps name the same `callback_path`, a `callback_path` is not an absolute path, or the section names no app
- **THEN** the server refuses to start and names what is wrong, instead of publishing an ambiguous association file

#### Scenario: App links not configured

- **WHEN** `[identity.app_links]` is absent
- **THEN** both paths return 404 with problem type `urn:stube:problem:not-found`
