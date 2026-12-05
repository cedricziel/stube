# Proposal: identity

## Why

Every other core change and every module needs to know who is calling and in which household: authorization resolves household roles from memberships, the API gateway and MCP host need verified bearer tokens, and Files and Photos need per-person data. Stube has no accounts, no login and no token issuer today, so nothing beyond `/healthz` and discovery can be protected.

## What Changes

New core crate `stube-identity` (core, not a module: the cross-cutting concern is identity for the API gateway, the MCP host, Files and Photos). It adds:

- **Accounts and households**: instance-wide accounts; households with memberships and roles `owner`, `admin`, `member`, `guest`; invitation links; the instance admin flag; first-run bootstrap of the first instance admin and first household through a one-time setup token.
- **Authentication**: passkeys (WebAuthn L3) as the primary credential; password plus mandatory TOTP as fallback; one-time recovery codes; browser login sessions; brute-force throttling; step-up re-authentication for sensitive account operations.
- **OAuth 2.1 authorization server and OpenID Provider**: authorization code with PKCE (S256 only), refresh token rotation with reuse detection, device authorization grant, token exchange for household switching and narrowing, client credentials for household service accounts, dynamic client registration, Client ID Metadata Documents, discovery metadata, JWKS with rotated Ed25519 keys, consent, revocation and introspection.
- **Tokens**: household-bound JWT access tokens with revocable `sid`, share-link tokens (`LinkTokenIssuer`), opaque refresh tokens, personal access tokens, app passwords for DAV and other protocol clients, the `stube_core::TokenVerifier` implementation the gateway and MCP host call, and the `stube admin token` CLI for minting test tokens.
- **Federation**: instance admins configure upstream OpenID Providers; accounts link upstream identities by `iss` + `sub`; households set join rules (invite-only by default, auto-join by verified email domain or claim value).
- **Minimal server-rendered pages**: `/setup`, `/login` (+ password, recovery and federated variants), `/logout`, `/consent`, `/device`, `/invite/{token}`, `/recover/{token}`, `/join`, `/account/security`, `/account/link/{provider}`. No web app.

### Endpoints added

Protocol (RFC-defined formats, not under `/api`):
`GET /.well-known/oauth-authorization-server`, `GET /.well-known/openid-configuration`, `GET /.well-known/oauth-protected-resource` (for `/api`), `links` in `GET /.well-known/stube`, `GET /oauth/jwks.json`, `GET /oauth/authorize`, `POST /oauth/token`, `POST /oauth/device_authorization`, `POST /oauth/register`, `POST /oauth/revoke`, `POST /oauth/introspect`, `GET|POST /oauth/userinfo`.

Core REST (`/api/v1`, RFC 9457 errors):

- Account: `GET|PATCH|DELETE /me`, `GET /me/session`, `GET|POST|DELETE /me/app-passwords[/{id}]`, `GET /me/export`, `GET|DELETE /me/sessions[/{id}]`, `GET|DELETE /me/passkeys[/{id}]`, `POST /me/passkeys/registration` + `/me/passkeys/registration/finish`, `PUT|DELETE /me/password`, `POST /me/recovery-codes`, `GET|POST|DELETE /me/tokens[/{id}]`, `GET|DELETE /me/federated-identities[/{id}]`, `GET /me/households`, `POST /invitations/accept`.
- Current household (from the token's `hh`): `GET|PATCH|DELETE /household`, `GET /household/members`, `PATCH|DELETE /household/members/{account}`, `GET|POST /household/invitations`, `DELETE /household/invitations/{id}`, `GET|POST|DELETE /household/join-rules[/{id}]`, `GET|POST|DELETE /household/service-accounts[/{id}]`, `POST /household/service-accounts/{id}/secret`, `GET /household/audit/recoveries`.
- Households: `POST /households`.
- Instance admin: `GET /admin/accounts`, `PATCH /admin/accounts/{id}`, `POST /admin/accounts/{id}/recovery-link`, `GET|POST /admin/households`, `PATCH /admin/households/{id}`, `GET|POST|PATCH|DELETE /admin/identity-providers[/{id}]`, `GET /admin/join-rules`, `PATCH /admin/join-rules/{id}`, `GET|DELETE /admin/clients[/{id}]`.

MCP: this change adds no MCP tools or resources. `core_whoami` (served by `mcp-host`) returns the same object as `GET /api/v1/me/session`; `core_list_households` mirrors `GET /api/v1/me/households`. The consent step renders `mcp-host`'s `ConsentExtension` sections for `/mcp`. Credential, token, federation and instance-admin operations are deliberately never exposed over MCP.

## Dependencies

Implementation order (R1): `core-foundation` (1), `api-gateway` (2), then this change (3). Household-management task groups require `authorization` (4) group 7; the share-link issuer requires `authorization` group 1; event emission and household purge require `jobs-and-events` (5) groups 10, 11 and 6; the MCP consent hook requires `mcp-host` (6) group 1. Groups are owned by `authorization`, not this change.

## Standards

OAuth 2.1 (draft-ietf-oauth-v2-1), RFC 7636 (PKCE), RFC 8628 (device grant), RFC 8693 (token exchange), RFC 7591 (DCR), draft-ietf-oauth-client-id-metadata-document (CIMD), RFC 8414 and OpenID Connect Discovery 1.0, OpenID Connect Core 1.0, RFC 7517/8037 (JWK, Ed25519), RFC 9068 (JWT access tokens), RFC 8707 (resource indicators), RFC 7009 (revocation), RFC 7662 (introspection), RFC 8252 (native apps), RFC 9470 (step-up), RFC 9728 (protected resource metadata), RFC 9207 (`iss` in responses), RFC 7617 (Basic auth for app passwords), RFC 9700 (OAuth security BCP), W3C WebAuthn Level 3, RFC 6238 (TOTP), RFC 9457 for `/api/v1` errors.

## Non-goals

- Open self-registration; email delivery (invitations are links); SMS factors.
- DPoP / mTLS sender-constrained tokens; PAR; JAR; front- and back-channel logout; upstream SAML or LDAP.
- Acting as a SCIM server; cross-instance federation.
- Compatibility layers: no Nextcloud login flow v2, app passwords or OCS user endpoints in the core; those belong in a removable adapter module.
- A web app: only the listed server-rendered pages. Flutter account screens come later.

## Capabilities

### New Capabilities

- `accounts`: accounts, households, memberships and roles, invitations, service accounts, instance admins and first-run bootstrap.
- `authentication`: credentials (passkeys, password + TOTP, recovery codes), login pages, browser sessions, throttling and step-up.
- `oidc-provider`: the OAuth 2.1 authorization server and OpenID Provider: clients, grants, consent, discovery and signing keys.
- `federation`: upstream OpenID Providers, identity linking and household join rules.
- `tokens`: access, refresh and personal access token formats, household binding, revocation, introspection and bearer resolution.

### Modified Capabilities

None.

## Impact

- New crate `server/crates/stube-identity`; the `stube` binary mounts its router and runs its bootstrap at startup.
- New tables in schema `core` (see design.md); new `[identity]` configuration section and master key secret.
- New dependencies: `webauthn-rs`, `argon2`, `totp-rs`, `jsonwebtoken`, `ed25519-dalek`, `openidconnect`, `reqwest` (rustls), `askama`, `chacha20poly1305`.
- `api-gateway` and `mcp-host` verify bearer tokens through this crate's `TokenVerifier`; `authorization` reads `core.memberships` live for household roles; the Dart client gains the `/api/v1` identity endpoints.
