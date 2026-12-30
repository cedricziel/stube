# Spec Delta: tokens

## Purpose

Defines the tokens Stube issues and accepts: household-bound JWT access tokens, share-link tokens, opaque refresh tokens, personal access tokens, app passwords, and how revocation, introspection, bearer verification into a `Principal` and test-token minting work.

## ADDED Requirements

### Requirement: Access token format

Access tokens SHALL be RFC 9068 JWTs with header `typ: at+jwt`, `alg: EdDSA` and `kid`, lifetime 10 minutes, and claims `iss`, `sub` (account global ID), `aud` (resource), `exp`, `iat`, `jti` (UUIDv7), `client_id`, `scope`, `hh` (household global ID, absent only on `instance:admin` tokens), `kind` (`user`, `agent`, `service` or `link`), `sid` (refresh family or browser session ID), and `auth_time` for interactive grants. No other private claims are issued, except on a device's sign-in.

#### Scenario: Decoded access token

- **WHEN** a client decodes an access token issued through the authorization code flow for household H
- **THEN** it finds `typ` `at+jwt`, `hh` = `stube:core:household:<H>`, `exp` - `iat` = 600 and a `kid` listed in the JWKS

### Requirement: Device sign-in is not a recent sign-in

The access token of a sign-in approved for a device SHALL carry `amr` = `["device"]`, a value of Stube's own, and the approving sign-in's `auth_time`. The server SHALL NOT count that time as a recent sign-in.

#### Scenario: Device token and step-up

- **WHEN** a request with a device's token needs a recent sign-in, straight after the approval, after a refresh or after a token exchange
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required`

### Requirement: Token kind

The `kind` claim SHALL be `service` for client credentials tokens, `agent` for OAuth tokens whose audience is `<public_url>/mcp`, `link` only for tokens minted through `LinkTokenIssuer`, and `user` otherwise. The token endpoint SHALL never issue a `link` token.

#### Scenario: MCP client token

- **WHEN** a dynamically registered client obtains a token for `resource=<public_url>/mcp`
- **THEN** the token's `kind` is `agent` and its `sub` is the user's account global ID

#### Scenario: Link kind never from the token endpoint

- **WHEN** a token request or token exchange asks for a token with kind `link` or presents a share-link token as `subject_token`
- **THEN** the token endpoint returns 400 with OAuth error `invalid_request` and issues nothing

### Requirement: Tokens bound to one household

Every access token except `instance:admin` tokens, and every refresh token, personal access token and app password, SHALL be bound to exactly one household. Bearer resolution SHALL reject a token when its household is suspended or deleted or the account's membership in it no longer exists; no request header or parameter can change the household of a request.

#### Scenario: Household header ignored

- **WHEN** a request with a token bound to A carries a header naming household B
- **THEN** the request acts in household A

#### Scenario: Membership removed mid-lifetime

- **WHEN** an account is removed from household A while its A access token is unexpired
- **THEN** the next request with that token returns 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: Token verification into a Principal

Identity SHALL implement `stube_sdk::TokenVerifier` per resource (`/api`, `/mcp`), returning a `Principal` with `account_id`, `household_id`, `membership_role` read live from the membership, `client_id`, `scopes`, `kind`, `link_id`, `token_id` (`jti`), `session_id` (`sid`) and `auth_time`. Wrong `aud`, unknown `kid`, bad signature, expiry beyond 30 s skew, a revoked `jti` or a `sid` revoked more than 30 s ago SHALL yield `urn:stube:problem:unauthenticated`.

#### Scenario: Role changed after issuance

- **WHEN** a member promoted to admin uses a token issued before the promotion
- **THEN** the resolved Principal's `membership_role` is `admin`

#### Scenario: Wrong audience

- **WHEN** a token with `aud` `<public_url>/mcp` is presented to `/api/v1/me`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Disabled account

- **WHEN** the account behind an unexpired token is disabled
- **THEN** the token is rejected with 401 `urn:stube:problem:unauthenticated`

#### Scenario: Logout reaches access tokens

- **WHEN** a client revokes its refresh token and then uses an access token of that family 31 seconds later
- **THEN** the request is rejected with 401 `urn:stube:problem:unauthenticated`

#### Scenario: Instance-admin token

- **WHEN** an `instance:admin` token is verified
- **THEN** the Principal has `household_id` none and `membership_role` none

### Requirement: Share-link tokens

Identity SHALL implement `LinkTokenIssuer`: it signs a 10-minute access token with `kind=link`, `sub=stube:core:link:<id>`, `hh`, the given scopes and `aud=<public_url>/api`, with no refresh token. The `/api` verifier accepts such tokens only after re-reading the link row; the `/mcp` verifier rejects them. A link Principal has `account_id` none and `link_id` set.

#### Scenario: Redeemed link token

- **WHEN** `authorization` redeems a valid share link and identity issues its token
- **THEN** `/api` verifies it into a `Link` principal with the link's household and scopes

#### Scenario: Link revoked

- **WHEN** the link is revoked or expires while its token is unexpired
- **THEN** the next `/api` request with that token returns 401 `urn:stube:problem:unauthenticated`

#### Scenario: Link token at /mcp

- **WHEN** a link token is presented to `/mcp`
- **THEN** it is rejected with 401

### Requirement: Opaque token formats

Refresh tokens SHALL have the form `stube_rt_<43 base64url chars>`, personal access tokens `stube_pat_<…>`, app passwords `stube_app_<…>` and client secrets `stube_cs_<…>` (each 43 base64url chars), each encoding 256 random bits. The server SHALL store only their SHA-256 hash and compare in constant time.

#### Scenario: Database leak

- **WHEN** an attacker reads the refresh token table
- **THEN** no stored value can be presented as a working token

### Requirement: Personal access tokens

An account SHALL be able to create personal access tokens through `POST /api/v1/me/tokens` (step-up required) with a name and the current household, valid only for `/api` with kind `user` (never `/mcp`), scopes no wider than the account holds there and never `instance:admin`, and an expiry of at most 365 days (default 90). The value is shown once; listings show name, prefix, household, scopes, expiry and last use.

#### Scenario: Create a PAT

- **WHEN** an account with recent authentication creates a token named `backup` with scope `files:read`
- **THEN** the response is 201 with the token value, and the token authenticates requests to `/api` in that household with scope `files:read`

#### Scenario: Expiry too long

- **WHEN** the requested expiry exceeds 365 days
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Scope beyond role

- **WHEN** a `member` requests a PAT with scope `core:admin`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried PAT creation

- **WHEN** `POST /api/v1/me/tokens` is retried with the same `Idempotency-Key`
- **THEN** one token exists and the stored response, kept sealed under the master key, returns the same value

#### Scenario: PAT at /mcp

- **WHEN** a PAT is presented to `/mcp`, or a PAT is requested with audience `/mcp`
- **THEN** `/mcp` answers 401 and the creation request is answered 400 with problem type `urn:stube:problem:validation`

#### Scenario: PAT for instance administration

- **WHEN** an instance admin requests a PAT with scope `instance:admin`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Personal access token revocation

An account SHALL be able to revoke its own personal access tokens through `DELETE /api/v1/me/tokens/{id}`; the token stops authenticating immediately.

#### Scenario: Revoke own PAT

- **WHEN** an account deletes its PAT
- **THEN** the response is 204 and the next request with that PAT returns 401

#### Scenario: Another account's PAT

- **WHEN** an account deletes a PAT ID that belongs to someone else
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried revocation

- **WHEN** the deletion is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

### Requirement: Token revocation endpoint

`POST /oauth/revoke` (RFC 7009) SHALL accept refresh and access tokens from the client they were issued to. Revoking a refresh token revokes its family and its `sid`; revoking an access token denies its `jti` until expiry. Unknown or foreign tokens, PATs and app passwords (revoked through `/api/v1/me`) SHALL still yield 200 without effect.

#### Scenario: App logout

- **WHEN** a client revokes its refresh token
- **THEN** the response is 200 and the family's refresh and access tokens stop working

#### Scenario: Revoke a token of another client

- **WHEN** client B submits client A's refresh token
- **THEN** the response is 200 and A's token remains valid

### Requirement: PAT and app password state checks

Verifying a personal access token or an app password SHALL apply the same state checks as access tokens: the account is active, the household is neither suspended nor deleted, and the membership exists; the role is read live.

#### Scenario: Disabled account

- **WHEN** the owner of a valid PAT or app password is disabled
- **THEN** the next request with it is rejected with 401 (`urn:stube:problem:unauthenticated` on `/api`, a protocol 401 on `/dav/`)

#### Scenario: Suspended household

- **WHEN** an instance admin suspends the household a PAT or app password is bound to
- **THEN** the next request with it is rejected with 401

### Requirement: Secret-bearing responses replay sealed

Responses that carry a secret (PAT and app-password values, client secrets, recovery codes, invitation URLs) SHALL be registered with the gateway's sealed idempotency replay, so the stored replay body is encrypted under a key derived from the master key and the `Idempotency-Key` value.

#### Scenario: Database dump during the replay window

- **WHEN** an attacker reads the idempotency table within 24 hours of a PAT creation
- **THEN** the stored body does not contain the PAT value in plaintext

### Requirement: App passwords

An account SHALL be able to create app passwords (`POST /api/v1/me/app-passwords`, step-up) for the current household, named per device, with module scopes it holds, never `core:*` or `instance:admin`. They authenticate only as the HTTP Basic password (username = account username) on protocol routes under `/dav/`, never on `/api` or `/mcp`, and yield kind `user` with `client_id` `app-password:<id>`. Only failures count, per username, and SHALL NOT block a valid one.

#### Scenario: DAV client signs in

- **WHEN** a CalDAV client sends Basic credentials with the account username and a valid app password scoped `calendar:read calendar:write`
- **THEN** the protocol route receives a `user` Principal with `client_id` `app-password:<id>` and those scopes

#### Scenario: App password on the API

- **WHEN** the same app password is sent as Basic or Bearer credentials to `/api/v1/me`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Wrong app password

- **WHEN** six wrong app passwords for one username arrive within 15 minutes
- **THEN** the sixth is answered with 429 `urn:stube:problem:rate-limited`

#### Scenario: Valid app password beside wrong ones

- **WHEN** wrong app passwords for a username have reached the limit and its owner's DAV client presents a valid one
- **THEN** the valid app password authenticates, and further wrong ones still get 429

#### Scenario: Valid app password under password attack

- **WHEN** the username is throttled for password logins and a DAV client presents a valid app password
- **THEN** the app password authenticates; the password-login limit does not apply to it

#### Scenario: Revoke an app password

- **WHEN** the account deletes the app password through `DELETE /api/v1/me/app-passwords/{id}`
- **THEN** the response is 204 and the next protocol request with it is rejected

#### Scenario: Another account's app password

- **WHEN** an account deletes an app password ID that belongs to someone else
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried creation

- **WHEN** `POST /api/v1/me/app-passwords` is retried with the same `Idempotency-Key`
- **THEN** one app password exists and the sealed stored response returns the same value

### Requirement: Token introspection endpoint

`POST /oauth/introspect` (RFC 7662) SHALL require client authentication and return `active: true` with `sub`, `client_id`, `scope`, `aud`, `exp`, `hh` and `kind` only for tokens issued to the calling client; every other token yields `{"active": false}`.

#### Scenario: Introspect own token

- **WHEN** a confidential client introspects one of its active refresh tokens
- **THEN** the response contains `active: true` and the token's `hh`

#### Scenario: Introspect foreign token

- **WHEN** it introspects a token issued to another client
- **THEN** the response is `{"active": false}`

#### Scenario: Unauthenticated introspection

- **WHEN** the call carries no client credentials
- **THEN** the response is 401 with OAuth error `invalid_client`

### Requirement: Test token minting CLI

The `stube` binary SHALL provide `stube admin token --household <id> --account <id> --scope <scopes> [--kind agent] [--resource api|mcp]`, which reads the server's own configuration, connects to the database directly, and prints an access token signed with the active key. It refuses accounts that are not members of the household, the kinds `service` and `link`, and the scope `instance:admin`. Minted tokens carry a fresh `sid`. It is meant for development and tests.

#### Scenario: Mint an agent token

- **WHEN** an operator runs `stube admin token --household <H> --account <A> --scope files:read --kind agent --resource mcp` for a member A of H
- **THEN** it prints a JWT with `hh` = H, `sub` = A, `kind` = `agent`, `aud` = `<public_url>/mcp`, and `/mcp` accepts it

#### Scenario: Account outside the household

- **WHEN** the account is not a member of the household
- **THEN** the command exits non-zero with an error naming the household and prints no token

#### Scenario: No database access

- **WHEN** the command cannot connect with the configured `database.url`
- **THEN** it exits non-zero and prints no token

### Requirement: Token revocation events

Identity SHALL emit `dev.stube.core.token.revoked` with data `sid` and `reason` in the household the token was bound to whenever a session-bearing token stops being valid early: logout or `/oauth/revoke`, refresh reuse or family revocation, PAT or app-password revocation, membership removal, and admin recovery. The event is committed with the revocation.

#### Scenario: App logout emits revocation

- **WHEN** a client revokes its refresh token for household H
- **THEN** one `dev.stube.core.token.revoked` event with the family's `sid` and reason `logout` is committed in H

#### Scenario: Revocation rolled back

- **WHEN** the revoking transaction fails
- **THEN** no `token.revoked` event is written and the token stays valid
