# Design: identity

## Context

See proposal.md for motivation. The server today is `stube-sdk` (module registry) and the `stube` binary (axum, `/healthz`, `/.well-known/stube`). Implementation order: `core-foundation` (1), `api-gateway` (2), `identity` (3), `authorization` (4), `jobs-and-events` (5), `mcp-host` (6).

From `core-foundation`: `Principal`, `Role`, `AccountId`, `TokenVerifier` in `stube-sdk`; `stube-db` with migrations tracked per source (`core/identity`), forward-only; `ctx.begin(&TxScope)` → `HouseholdTx` / `InstanceTx`; RLS helpers `core.enable_tenant_isolation`, `core.enable_instance_scope`, `core.in_instance_scope()`; `core.households` (id, name, created_at, deleted_at); the `Sealer` service under `[server] master_key_file`; `testing::TestDb`; sectioned configuration; `Problem`. From `api-gateway`: route registration with `RouteMeta` (scopes, `idempotency: Replay | ReplaySealed | None`), authentication against `TokenVerifier`, household binding, protocol mounts under `/dav/` with `auth: [bearer, app_password]`. Later changes supply `Authz` and `LinkTokenIssuer` (authorization), `Events` and jobs (jobs-and-events), and `ConsentExtension` (mcp-host); Decision 11 sequences those.

## Goals / Non-Goals

**Goals:**

- One crate, `stube-identity`, owning every identity table, the OAuth/OIDC endpoints, the login pages and token verification.
- A small, auditable authorization server written against well-reviewed primitives, passing the OpenID Foundation conformance "Basic OP" and "Config OP" plans.
- Instance-admin status reaches household data only through the audited recovery link, never through tokens or listings.

**Non-Goals:**

- A general-purpose IdP product (no SAML, LDAP, SCIM, per-household branding).
- High availability across several server processes: rate-limit state and key rotation assume one process with one database.

## Decisions

### 1. Crate boundary

`server/crates/stube-identity` depends on `stube-sdk` and `stube-db`. Modules never depend on it.

| module       | owns                                                                                                                                  |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------- |
| `store`      | sqlx queries for all identity tables, migrations under `migrations/`                                                                  |
| `accounts`   | accounts, household settings, memberships, invitations, service accounts, instance admin, bootstrap, household purge                  |
| `authn`      | passkeys, password + TOTP, recovery codes, sessions, throttling, step-up                                                              |
| `oauth`      | clients (first-party, DCR, CIMD, service), authorize, prompt/max_age, consent + extensions, token grants, device, discovery           |
| `tokens`     | JWT mint/verify, signing keys + rotation, opaque tokens, PATs, app passwords, revocation, introspection, verifiers, `LinkTokenIssuer` |
| `federation` | upstream providers, upstream RP flow, linking, join rules and offers                                                                  |
| `pages`      | askama templates and handlers for the server-rendered pages, CSRF                                                                     |
| `api`        | `/api/v1` handlers for the endpoints in proposal.md                                                                                   |
| `cli`        | `stube admin token`                                                                                                                   |

Public surface used by the binary:

```rust
pub struct Identity { /* Arc'd services */ }
impl Identity {
    pub fn start(db: Db, sealer: Arc<dyn Sealer>, cfg: IdentityConfig, clock: Arc<dyn Clock>)
        -> BoxFuture<'static, Result<Self, Error>>;          // bootstrap check, key rotation task
    pub fn routes(&self) -> Vec<RouteSpec>;                   // /api/v1 identity resources with RouteMeta
    pub fn protocol_router(&self) -> axum::Router;            // /.well-known/oauth-*, openid-configuration, oauth-protected-resource, /oauth/*, pages
    pub fn token_verifier(&self, resource: Resource) -> Arc<dyn TokenVerifier>;   // one per audience
    pub fn app_password_verifier(&self) -> Arc<dyn AppPasswordVerifier>;          // for /dav/ protocol routes
    pub fn link_token_issuer(&self) -> Arc<dyn LinkTokenIssuer>;                  // for authorization
    pub fn set_consent_extensions(&self, exts: Vec<Arc<dyn ConsentExtension>>);   // from mcp-host
}
pub enum Resource { Api, Mcp }
```

All async trait methods return `BoxFuture` (no `async_trait`). `TokenVerifier` takes no audience, so the binary wires one instance per resource. `Module` and `ModuleCtx` do not change, so no WIT impact.

### 2. Library choices

| need               | crate                                                                                      | why / alternative rejected                                                                                                                          |
| ------------------ | ------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| WebAuthn           | `webauthn-rs` 0.5 (`danger-allow-state-serialisation`, `conditional-ui`)                   | Audited, passkey-first API, discoverable credentials. State serialisation lets ceremony state live in Postgres. `passkey-rs` is authenticator-side. |
| password hashing   | `argon2` (RustCrypto), Argon2id m=19456 KiB, t=2, p=1                                      | OWASP baseline. bcrypt rejected (72-byte limit). App passwords are 256-bit random, so SHA-256 suffices for them.                         |
| TOTP               | `totp-rs` with `otpauth`, `qr` (SVG)                                                       | RFC 6238 plus provisioning URI and QR in one crate.                                                                                                 |
| JWT                | `jsonwebtoken` 9 (EdDSA, RS256), `ed25519-dalek` 2 and `rsa` 0.9 for keygen and JWK export | Small, maintained. `josekit` pulls OpenSSL. RS256 exists only because OIDC Discovery requires it for ID tokens.                                     |
| upstream OIDC      | `p256`, `rsa`, `ed25519-dalek`, already in the tree | Discovery, code exchange and ID-token checks (signature, `iss`, `aud`, `exp`, `nonce`) are small and share the provider's JWS code. `openidconnect` 4 pins `rsa` 0.9, which has RUSTSEC-2023-0071. |
| HTTP egress        | `reqwest` (rustls, `no_proxy()`) with a custom `Resolve` that drops non-global IPs         | One SSRF guard for CIMD and upstream discovery.                                                                                                     |
| templates          | `askama`                                                                                   | Compile-time checked, auto-escaping.                                                                                                                |
| at-rest encryption | core-foundation's `Sealer`                                                                 | One key-versioned AEAD for the instance (R27); identity keeps no key of its own.                                                                    |
| hashing/compare    | `sha2`, `subtle`, `rand` (OsRng), `base64ct`                                               | Constant-time compare.                                                                                                                              |

The OAuth server itself is hand-written: no Rust crate provides a maintained OAuth 2.1 AS with device grant, token exchange and CIMD (`oxide-auth` targets OAuth 2.0 and is unmaintained). Its surface is kept small and covered by the conformance suite (task group 29).

### 3. Data model (schema `core`)

Identity tables are instance-level infrastructure read before any household is selected (login, invitation lookup, token issuance). Every table is declared with `core.enable_instance_scope(tbl, '{SELECT,INSERT,UPDATE,DELETE}')` and accessed through `InstanceTx`. `core.memberships`, `core.join_blocks`, `core.invitations` and `core.consent_grants` additionally call `core.enable_tenant_isolation(tbl)`, so a `HouseholdTx` sees its own household's rows; membership changes, the join block a leave or removal writes, and their events (Decision 13) share one `HouseholdTx`, and the consent step writes the grant and calls `ConsentExtension::on_granted` (which inserts into `core.mcp_approvals` only through a `HouseholdTx`) in one `HouseholdTx` of the bound household. No policy is written by hand. `core.households` belongs to core-foundation; identity creates rows through `Households::create` and keeps suspension in `core.household_settings`. Groups belong to `authorization`. IDs are UUIDv7; 256-bit opaque secrets are SHA-256 hashes unless noted; low-entropy secrets are never stored as bare hashes (recovery codes: Decision 8); `*_sealed` columns hold `Sealer` output.

```sql
CREATE TABLE core.accounts (
  id uuid PRIMARY KEY, kind text NOT NULL CHECK (kind IN ('person','service')),
  username text NOT NULL UNIQUE CHECK (username = lower(username)),
  display_name text NOT NULL, email text, email_verified boolean NOT NULL DEFAULT false,
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active','disabled')),
  instance_admin boolean NOT NULL DEFAULT false, version bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL, last_login_at timestamptz);
CREATE TABLE core.household_settings (
  household_id uuid PRIMARY KEY REFERENCES core.households ON DELETE CASCADE, suspended_at timestamptz,
  version bigint NOT NULL DEFAULT 1);
CREATE TABLE core.memberships (
  household_id uuid REFERENCES core.households ON DELETE CASCADE,
  account_id uuid REFERENCES core.accounts ON DELETE CASCADE,
  role text NOT NULL CHECK (role IN ('owner','admin','member','guest')),
  created_at timestamptz NOT NULL, PRIMARY KEY (household_id, account_id));
CREATE TABLE core.join_blocks (household_id uuid REFERENCES core.households ON DELETE CASCADE, account_id uuid,
  reason text NOT NULL CHECK (reason IN ('removed','left','declined')), PRIMARY KEY (household_id, account_id));
CREATE TABLE core.invitations (
  id uuid PRIMARY KEY, household_id uuid NOT NULL REFERENCES core.households ON DELETE CASCADE,
  token_hash bytea NOT NULL UNIQUE, role text NOT NULL, max_uses int NOT NULL, uses int NOT NULL DEFAULT 0,
  expires_at timestamptz NOT NULL, revoked_at timestamptz, created_by uuid NOT NULL);
CREATE TABLE core.recovery_audit (id uuid PRIMARY KEY, account_id uuid NOT NULL, issued_by uuid NOT NULL,
  issued_at timestamptz NOT NULL, used_at timestamptz);

-- credentials
CREATE TABLE core.passkeys (id uuid PRIMARY KEY, account_id uuid NOT NULL REFERENCES core.accounts ON DELETE CASCADE,
  credential_id bytea NOT NULL UNIQUE, passkey jsonb NOT NULL, name text NOT NULL, sign_count bigint NOT NULL,
  possibly_cloned boolean NOT NULL DEFAULT false, created_at timestamptz NOT NULL, last_used_at timestamptz);
CREATE TABLE core.password_credentials (account_id uuid PRIMARY KEY REFERENCES core.accounts ON DELETE CASCADE,
  phc text NOT NULL, totp_secret_sealed bytea NOT NULL, totp_last_step bigint NOT NULL DEFAULT 0,
  updated_at timestamptz NOT NULL);
CREATE TABLE core.recovery_codes (account_id uuid REFERENCES core.accounts ON DELETE CASCADE,
  code_mac bytea NOT NULL, used_at timestamptz, PRIMARY KEY (account_id, code_mac));   -- DerivedKey::mac, Decision 8
CREATE TABLE core.webauthn_ceremonies (id uuid PRIMARY KEY, kind text NOT NULL, state jsonb NOT NULL,
  account_id uuid, expires_at timestamptz NOT NULL);
CREATE TABLE core.sessions (id uuid PRIMARY KEY, token_hash bytea NOT NULL UNIQUE, account_id uuid NOT NULL
  REFERENCES core.accounts ON DELETE CASCADE, restricted boolean NOT NULL DEFAULT false, amr text[] NOT NULL,
  auth_time timestamptz NOT NULL, csrf_secret bytea NOT NULL, pending jsonb, created_at timestamptz NOT NULL,
  last_seen_at timestamptz NOT NULL, ip inet, user_agent text);
CREATE TABLE core.rate_limits (scope text, key text, window_start timestamptz NOT NULL, count int NOT NULL,
  PRIMARY KEY (scope, key));
CREATE TABLE core.one_time_links (id uuid PRIMARY KEY, kind text NOT NULL CHECK (kind IN ('setup','recovery')),
  token_hash bytea NOT NULL UNIQUE, account_id uuid, issued_by uuid, expires_at timestamptz, used_at timestamptz);

-- OAuth
CREATE TABLE core.oauth_clients (id text PRIMARY KEY,   -- opaque id, CIMD URL, 'stube-app', 'stube-cli'
  kind text NOT NULL CHECK (kind IN ('first_party','dynamic','cimd','service')),
  name text NOT NULL, redirect_uris text[] NOT NULL, grant_types text[] NOT NULL,
  auth_method text NOT NULL CHECK (auth_method IN ('none','client_secret_basic')),
  id_token_alg text NOT NULL DEFAULT 'RS256' CHECK (id_token_alg IN ('RS256','EdDSA')),
  secret_hash bytea, service_account_id uuid REFERENCES core.accounts ON DELETE CASCADE,
  allowed_scopes text[], metadata jsonb NOT NULL DEFAULT '{}', metadata_expires_at timestamptz,
  created_at timestamptz NOT NULL, last_used_at timestamptz);
CREATE TABLE core.consent_grants (account_id uuid, client_id text REFERENCES core.oauth_clients ON DELETE CASCADE,
  household_id uuid NOT NULL REFERENCES core.households ON DELETE CASCADE,   -- tenant-isolated scopes text[] NOT NULL,
  resource text NOT NULL CHECK (resource IN ('api', 'mcp', 'legacy')),   -- migration 0012; 'legacy' = recorded before the audience was kept
  updated_at timestamptz NOT NULL, PRIMARY KEY (account_id, client_id, household_id, resource));
CREATE TABLE core.authorization_codes (code_hash bytea PRIMARY KEY, client_id text NOT NULL, account_id uuid NOT NULL,
  household_id uuid, redirect_uri text NOT NULL, code_challenge text NOT NULL, resource text NOT NULL,
  scopes text[] NOT NULL, nonce text, session_id uuid NOT NULL, auth_time timestamptz NOT NULL,
  expires_at timestamptz NOT NULL, used_at timestamptz, family_id uuid,
  amr text[] NOT NULL DEFAULT '{}');   -- the session's amr, for the ID token
CREATE TABLE core.refresh_families (id uuid PRIMARY KEY,   -- = sid
  client_id text NOT NULL, account_id uuid NOT NULL, household_id uuid,   -- NULL only for instance:admin
  resource text NOT NULL, scopes text[] NOT NULL, auth_time timestamptz NOT NULL,
  created_at timestamptz NOT NULL, absolute_expires_at timestamptz NOT NULL, revoked_at timestamptz,
  amr text[] NOT NULL DEFAULT '{}');   -- copied from the code, for ID tokens issued at refresh
CREATE TABLE core.refresh_tokens (token_hash bytea PRIMARY KEY, family_id uuid NOT NULL REFERENCES core.refresh_families
  ON DELETE CASCADE, issued_at timestamptz NOT NULL, idle_expires_at timestamptz NOT NULL, rotated_at timestamptz,
  successor_hash bytea, retries smallint NOT NULL DEFAULT 0);   -- migration 0018; refresh_families gains retried_at
CREATE TABLE core.revoked_sids (sid uuid PRIMARY KEY, revoked_at timestamptz NOT NULL, expires_at timestamptz NOT NULL);
CREATE TABLE core.revoked_jti (jti uuid PRIMARY KEY, expires_at timestamptz NOT NULL);
CREATE TABLE core.device_authorizations (device_code_hash bytea PRIMARY KEY, user_code text NOT NULL UNIQUE,  -- keyed hash, §5b
  client_id text NOT NULL, scopes text[] NOT NULL, resource text NOT NULL, interval_s int NOT NULL,
  last_poll_at timestamptz, expires_at timestamptz NOT NULL,
  status text NOT NULL CHECK (status IN ('pending','approved','denied','consumed')),
  account_id uuid, household_id uuid, auth_time timestamptz);
CREATE TABLE core.signing_keys (kid text PRIMARY KEY, alg text NOT NULL CHECK (alg IN ('EdDSA','RS256')),
  private_key_sealed bytea NOT NULL, public_jwk jsonb NOT NULL, publish_at timestamptz NOT NULL,
  activate_at timestamptz NOT NULL, retire_at timestamptz, unpublish_at timestamptz);
CREATE TABLE core.personal_access_tokens (id uuid PRIMARY KEY, token_hash bytea NOT NULL UNIQUE,
  prefix text NOT NULL, account_id uuid NOT NULL REFERENCES core.accounts ON DELETE CASCADE,
  household_id uuid NOT NULL REFERENCES core.households ON DELETE CASCADE, name text NOT NULL,
  resource text NOT NULL, scopes text[] NOT NULL, expires_at timestamptz NOT NULL,
  last_used_at timestamptz, created_at timestamptz NOT NULL);
CREATE TABLE core.app_passwords (id uuid PRIMARY KEY, token_hash bytea NOT NULL UNIQUE, prefix text NOT NULL,
  account_id uuid NOT NULL REFERENCES core.accounts ON DELETE CASCADE,
  household_id uuid NOT NULL REFERENCES core.households ON DELETE CASCADE, name text NOT NULL,
  scopes text[] NOT NULL, last_used_at timestamptz, created_at timestamptz NOT NULL);

-- federation
CREATE TABLE core.identity_providers (id uuid PRIMARY KEY, slug text NOT NULL UNIQUE, display_name text NOT NULL,
  issuer text NOT NULL UNIQUE, client_id text NOT NULL, client_secret_sealed bytea, scopes text[] NOT NULL,
  enabled boolean NOT NULL, allow_account_creation boolean NOT NULL, trusted_for_auto_join boolean NOT NULL);
CREATE TABLE core.federated_identities (id uuid PRIMARY KEY, account_id uuid NOT NULL REFERENCES core.accounts
  ON DELETE CASCADE, provider_id uuid NOT NULL REFERENCES core.identity_providers, iss text NOT NULL,
  sub text NOT NULL, email text, linked_at timestamptz NOT NULL, UNIQUE (iss, sub));
CREATE TABLE core.federated_flows (state_hash bytea PRIMARY KEY, browser_hash bytea NOT NULL,
  provider_id uuid NOT NULL REFERENCES core.identity_providers ON DELETE CASCADE,
  session_id uuid REFERENCES core.sessions ON DELETE CASCADE, nonce text NOT NULL, code_verifier text NOT NULL,
  next text NOT NULL, fresh boolean NOT NULL, created_at timestamptz NOT NULL);
-- no cascade from the provider: deleting one that people sign in through is a conflict
CREATE TABLE core.household_join_rules (id uuid PRIMARY KEY,
  household_id uuid NOT NULL REFERENCES core.households ON DELETE CASCADE,
  provider_id uuid NOT NULL REFERENCES core.identity_providers ON DELETE CASCADE,
  match_kind text NOT NULL CHECK (match_kind IN ('email_domain','claim')), claim text, value text NOT NULL,
  role text NOT NULL CHECK (role IN ('member','guest')),
  status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','active')), approved_by uuid);
```

Invariants are enforced in the mutating transaction after `SELECT … FOR UPDATE` on the affected rows: at least one owner per non-deleted household; at least one active instance admin (flag, status, deletion); at least one sign-in method per person account, where a passkey with `possibly_cloned` does not count and may always be deleted.

Passkey verification (WebAuthn Level 3 §6.1.1, §7.2): the assertion handler locks the passkey row, rejects it outright when `possibly_cloned` is true, and otherwise compares counters; when either counter is non-zero, an asserted counter that is not greater than the stored one sets `possibly_cloned` in the same transaction and fails (the counter in the stored `passkey` JSON decides; `sign_count` mirrors it). A higher counter after the flag is never accepted, because the server cannot tell which copy is genuine. Both counters 0 is the synced-authenticator case and is accepted.

### 4. Token formats

- **Access token** (RFC 9068), EdDSA: header `{"typ":"at+jwt","alg":"EdDSA","kid":…}`. Claims: `iss`, `sub`, `aud`, `exp`, `iat`, `jti`, `client_id`, `scope`, `hh` (absent on `instance:admin`), `kind`, `sid`, `auth_time`. Example:
  `{"iss":"https://home.example","sub":"stube:core:account:0190…","aud":"https://home.example/api","exp":…,"iat":…,"jti":"0190…","client_id":"stube-app","scope":"openid files:read files:write","hh":"stube:core:household:0190…","kind":"user","sid":"0190…","auth_time":…}`
- **Link token**: same format, `sub` = `stube:core:link:<id>`, `kind` = `link`, `aud` = `<public_url>/api`, `sid` = link ID, 10 min, issued only by `LinkTokenIssuer`.
- **ID token**: RS256 by default (EdDSA if the client chose it), `typ: JWT`, `aud` = client_id, 10 min; `amr` values `hwk`, `pwd`+`otp`, `fed`, `rec`; `sid`.
- **`sid`**: refresh family ID for code, device and exchange grants; browser session ID is never put into access tokens (sessions do not authenticate `/api`); a fresh random UUID for client credentials and CLI tokens.
- **Opaque**: `stube_rt_`, `stube_pat_`, `stube_app_`, `stube_cs_` + base64url(32 random bytes); invitations, setup and recovery links and device codes are base64url(32 bytes) without prefix.
- **Lifetimes**: auth code 60 s; access/ID/link token 600 s; refresh 30 d idle / 90 d absolute; device code 600 s; session 7 d idle / 30 d absolute; invitations ≤ 30 d; recovery links 1 h; ceremony state 5 min.

`TokenVerifier` order: prefix `stube_pat_` → PAT lookup by hash (only in the `/api` verifier; the `/mcp` verifier rejects PATs), then the same account/household/membership checks as below; otherwise JWT verify (kid published, alg EdDSA, `aud` = resource, ±30 s skew) → `revoked_jti` → `revoked_sids` (read in the same query as `revoked_jti` rather than from an in-process cache, so a revocation by any instance applies to the next request, well within the spec's 30 s) → for `kind=link` (only in the `/api` verifier) call `stube_sdk::LinkLookup::lookup(link_id)` (implemented by authorization) and reject a missing, revoked or expired link; otherwise one `InstanceTx` query for account status, household `deleted_at`/`suspended_at` and the live membership role. Failures return `Problem` `unauthenticated`. The gateway's household-binding layer repeats the membership check (R3). The Principal carries `auth_time` from the claim (R62) for step-up checks. Group 14 ships the JWT path; PATs join it in group 15 and link tokens in group 25, and until then both are rejected. The published keys are cached for 60 s, and for at most 120 s while they cannot be read again (they are published 24 h before they sign), so a forged token costs no database work; the principal's `core:admin` follows the live role as at issuance.

Identity implements `stube_sdk::AppPasswordVerifier` (defined by core-foundation next to `TokenVerifier`): `verify(username, password) -> BoxFuture<Result<Principal, Problem>>` hashes the presented value and looks it up by `token_hash` (256 random bits, so a wrong guess cannot match), then checks `account.username`, account status, household `suspended_at`/`deleted_at` and membership. Only then does a failure count, in the `app_password:username` bucket, and a full bucket turns the 401 into a 429. No bucket blocks a valid app password: otherwise anybody who knows a username could keep its owner's devices out. Looking up every guess does not make guessing easier, and the gateway's per-IP limit bounds the lookups. It returns kind `User`, `client_id = app-password:<id>`. Failures count in `app_password:username` only: `AppPasswordVerifier::verify(username, password)` carries no client IP, so the `app_password:ip` bucket waits for an SDK change that passes it, and the gateway's own per-IP limit stands in front of the routes. It is wired only into `/dav/` protocol routes.

### 5. Endpoints

Protocol and page endpoints: proposal.md and the `authentication` and `oidc-provider` specs. Token endpoint grants: `authorization_code`, `refresh_token`, `urn:ietf:params:oauth:grant-type:device_code`, `urn:ietf:params:oauth:grant-type:token-exchange` (subject token types `…:access_token` and `…:refresh_token`; extension parameter `household` = household global ID), `client_credentials`. Identity serves `/.well-known/oauth-protected-resource/api` for `/api` (RFC 9728 §3.1) and adds `links.oauth-authorization-server` and `links.openid-configuration` to `/.well-known/stube`; mcp-host serves the `/mcp` resource metadata.

`/api/v1` routes are registered as `RouteSpec`s, contributed when the server loads; their handlers reach identity's services through a handle the binary fills once identity started (until then they answer `not-ready`). `GET /me`, `GET /me/session` and `GET /me/households` declare `ScopeLevel::ExtraOnly` and accept `core:read` or `instance:admin` themselves, so the web desktop's admin token (which carries no household scopes) reads its own account; `/api/v1/admin/*` declares `ExtraOnly` with the extra scope `instance:admin`. `RouteMeta.idempotency = ReplaySealed` for `POST /me/tokens`, `POST /me/app-passwords`, `POST /me/recovery-codes`, `POST /household/invitations`, `POST /household/service-accounts`, `POST /household/service-accounts/{id}/secret`; `Replay` for other household mutations. Admin routes run with an `instance:admin` token that has no household, so the gateway ignores `Idempotency-Key` there (R29); every admin mutation is a full-state set, so a retry is harmless. `POST /admin/accounts/{id}/recovery-link` declares `IdempotencyMode::None`, because admin `POST` routes otherwise replay (jobs-and-events): a retry makes a new link that replaces the first, and no copy of a link is kept, sealed or not. It has no MCP tool; a `ParityExemption` names a contributed tool, so the exemption is recorded here and in the route's module.

### 5a. Retry after a lost refresh reply

A rotated refresh token used to be dead at once, so a reply lost on a weak connection signed the person out at the next refresh (#1358). The `refresh_token` grant now accepts it again under the limits of the `oidc-provider` spec.

- **Still detects theft.** RFC 9700 §4.14.2 asks for rotation in which one of two holders of a stolen token ends up presenting an invalidated one; it does not mention a grace period. That still holds: a retry kills the earlier successor, so of two parties that both keep refreshing one presents a dead token and the family is revoked. Someone who took the first reply and stays silent keeps nothing, because the retry also ends the family's earlier access tokens and the web sessions handed over since the rotation. Without that, a stolen reply could begin a web session of up to 90 days that nothing reveals.
- **State.** `refresh_tokens.successor_hash` names the current successor (a hash), `retries` counts. A discarded successor is a rotated token without a successor, so the ordinary reuse rule covers it, as it does tokens rotated before migration 0018 and those an exchange spent.
- **Serialisation.** The presented token's row is locked, and only then are the family and the clock read, so a request that waited decides by the time it runs. Then the successor is spent with `UPDATE … WHERE rotated_at IS NULL`, then the family row is updated. Every grant locks in the order token, family, child families. Signing out everywhere and ending a member's access lock an account's families in the same order, apps before the web sessions handed over from them; otherwise PostgreSQL could cancel the sign-out as a deadlock with a retry.
- **60 seconds, 3 retries.** The apps give up on a refresh after 30 s, so 60 s leaves one full attempt. Three retries cover quick connection failures and bound the tokens one rotation can issue. The time runs from the rotation and never restarts.
- **Access tokens.** The answer time of an access token is its `exp` less 600 s. `refresh_families.retried_at` is the answer time of the last retry, and the verifiers refuse every token of the family with an earlier one. Token times are whole seconds, so a retry is dated at least one second after the rotation and after the last retry, even when all of them happen in the same second; later refreshes are never dated before `retried_at`. Only `exp` carries that date: `iat` stays the real time, because some clients refuse a token whose `iat` is ahead of their clock. A token from a retry can therefore live up to 603 s. A retry that would be dated more than 3 s ahead counts as reuse, so nobody can push `exp` further by repeating refreshes; three retries of one rotation always fit. An exchanged access token keeps its subject's `exp` and with it the answer time.
- **All clients.** The retry applies to every client that holds a refresh token, third-party and MCP clients too, because their replies get lost as well. What a thief can do with a stolen token (Risks) is the same for them.
- **Clock set back.** Tokens may not be dated before `retried_at`, so after the server clock moved back a new access token would live longer by the size of the step. A refresh or exchange refuses that instead. Up to 10 minutes it answers 503 and spends nothing: the apps and the BFF keep their token on any answer but `invalid_grant`, so a small correction delays them and signs nobody out. After a larger step only a sign-in retried within that time is affected, and it signs in again.
- **Handoff codes.** A code stores the answer time of the access token that asked for it (`core/web` migration 4), and redemption compares that with `retried_at` under the family's row lock. The time the code was made says nothing: a code made while the retry waits for a lock, or later with a token already discarded, would look new.
- **Other credentials made with an access token.** An invitation, app password, personal access token or passkey that the discarded access token created stays, as it does when a family is revoked. Creating a personal credential needs a sign-in at most 10 minutes old. A photo download address works for one minute and only with a valid access token of the same session.
- **Exchange stays strict.** A lost reply to a household switch does sign the person out, at the next refresh. Allowing the retry at the server would not prevent that: the app keeps its old access token and presents the old refresh token minutes later, as a refresh, which would then move it silently into a household whose switch it reported as failed. It needs the app to repeat the switch itself. The person is at the screen, and switching is rare, so this is left for a separate change.
- **Not covered.** An app that cannot reach the server again within 60 s of the rotation still has to sign in again. So does one whose timed-out request reaches the server after its retry: that late request counts as a further retry and discards the token the app just stored. `TokenManager` therefore cancels a request when it times out, which closes the connection; a request that a proxy already passed on can still arrive late.

### 5b. Device authorization grant

`stube-tv` is a first-party public client, so the TV app needs no registration and hard-codes its ID. Anybody can use that ID, and a stranger can start a request and send somebody the link. The approval page can only ask the person to compare the code; what a wrong answer gives away is bounded by the scopes, which one list limits to reading photos and music, and the names of the person and the household.

Registered clients and metadata documents do not get the grant. Their names are free, so a stranger could ask for writing rights as "Stube TV". Before they get it, three things must be true: an administrator of the household or the instance has let the client in beforehand; the page shows its name as unverified and names every scope in each language; and `core:admin`, `instance:admin` and `/mcp` stay out of reach.

**Sign-in time.** The refresh family keeps the `auth_time` of the browser sign-in that approved it, because "signed out since" is compared with it. That time says nothing about who holds the device, so the family's `amr` is `device`, a value of Stube's own that RFC 8176 does not register. Access tokens repeat it, and the verifier then gives the principal no `auth_time`; every step-up check, in identity, the gateway and the blob store, refuses such a principal. Refresh and exchange carry the value on.

**User code.** Eight of twenty letters are 34 bits, too few for a bare hash, so `user_code` holds `Sealer::derive("identity/device-user-code/v1", "").mac(code)`. No released server wrote the column, so there is no migration and an older server still starts on the database.

**Ending.** Ending an account's sign-ins deletes the requests it approved, after its sessions and before its refresh families: an approval holds its session's row and a redemption holds the request's, so the sign-out waits for either and ends what it left. Ending an account's access to a household deletes the requests approved for it.

### 6. Household binding, switching and instance-admin tokens

Every grant row carries `household_id`. Switching households is token exchange of the current refresh token with `household`: the token rotates and its family (same `sid`, same absolute expiry and `auth_time`) is re-bound to the new household. Exchange of an access token returns only an access token with the subject's `exp`. The exchanging client must be the subject token's client. Third-party clients need an existing consent grant for the target household and for the audience of the issued token: a grant is bound to one resource (`api` or `mcp`), so an `/api` grant never covers `/mcp` and the reverse, and independent approvals coexist as separate rows. A row recorded before migration 0012 is kept as `legacy`, which matches neither resource; its client is asked for fresh consent once per household before the authorize fast path or an exchange works again (existing refresh families keep refreshing).

Exchange computes the issued scope as `requested ∩ subject.scope`, then drops `core:admin` unless the live role in the target household is `owner` or `admin`, then, for a non-first-party client, intersects with `consent_grants.scopes` for (account, client, target household); a requested scope missing from the grant is `consent_required`, as at `/oauth/authorize`. The audience stays the subject's resource (`refresh_families.resource` for a refresh token). Changing it is allowed only when the consent step already ran for that resource and household: for `<public_url>/mcp` the token endpoint calls every applicable `ConsentExtension::needs_consent(account, client, household)` and answers `consent_required` while any returns true, for first-party clients too. Exchange never calls `on_granted`; `core.mcp_approvals` is written only by the authorize consent transaction (Decision 3), so a resource-less (`legacy`) consent grant is never read as MCP approval and an `/mcp` grant never lets `/api` skip its consent page. The re-bound refresh family's `household_id`, `scopes` and `resource` are updated in the rotating transaction, so a later refresh issues only the narrowed scope (RFC 8693 §2.1 leaves the issued scope to the server's policy; this is that policy).

`stube-app` redirects: `https://stube.58lab.org/oauth/app-callback` is a claimed `https` redirect (RFC 8252 §7.2). The app-link domain is a build-time setting of the first-party apps (their Associated Domains entitlement and Android intent filter) and defaults to `stube.58lab.org`, the project's public instance. The Stube instance on that domain serves `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association` from `[identity.app_links]` (Android package and signing-certificate SHA-256 fingerprints, iOS team and bundle ids), naming the signed Stube apps, so Android and iOS deliver the redirect only to those apps; other instances accept the same claimed redirect because it belongs to the client registration, not to the instance; the page itself shows only "open the Stube app" and logs no query string, and a stolen code is still useless without the PKCE verifier. Current Photos and General builds use a private-use redirect each instead (RFC 8252 §7.1): `dev.stube.photos.auth:/oauth/callback` and `dev.stube.general.auth:/oauth/callback`. A self-hosted server's people then need no other host to sign in. The cost is that another app can register the scheme and ask as `stube-app` with its own PKCE verifier, so a scheme redirect proves nothing about the app: the person must sign in or continue on the "Continue as" page (RFC 8252 §8.6), and no `stube-app` redirect gets `instance:admin`. `dev.stube.app:/oauth/callback` stays from early desktop builds. On every redirect the "Continue as" page names the household, and names `core:admin` and `instance:admin` when either would be issued; neither is issued without that confirmation.

`instance:admin` tokens come only from a first-party client whose redirect is on the instance's own `public_url` origin (the web desktop's backend-for-frontend client, registered by the `client-architecture` change), never from `stube-app`: the shared app-link host's association files are outside the issuing instance's control, so they cannot prove which app receives an admin code. They come through the authorization code flow, carry no `hh`, may hold only OpenID scopes besides `instance:admin`, and live in their own refresh family with `household_id NULL`. Admin mutations require `auth_time` within 10 minutes; the web desktop gets a fresh one with `max_age=0`. The mobile apps administer nothing instance-wide.

### 7. Rate limiting

Fixed-window counters in `core.rate_limits` (`INSERT … ON CONFLICT DO UPDATE … RETURNING count`), checked before credential evaluation, except for app passwords (§4). Scopes: `login:username` 5/15 min (password, TOTP, recovery code; key = normalised submitted username, so unknown names count identically), `app_password:username` 5/15 min (failures only; no IP-keyed bucket until the verifier receives the client IP), `login:ip` 30/15 min (all failures including passkeys), `device:ip`/`device:session` 10/15 min, `passkey_start:ip` and `federated_start:ip` 60/15 min each (starts, not failures; apart, because any website can make a visitor's browser open `/login/federated/{slug}` and must not use up passkey sign-in), `setup:ip` 5/15 min, `invite:ip` 20/15 min, `device_start:ip` 20/15 min, `dcr:ip` 10/h, `cimd:ip` 20/h, `client_auth:client` 10/min. Password checks against unknown usernames hash a dummy PHC. The gateway's own per-IP and per-account limits (R32) sit in front of `/api`.

Client IP: identity's pages and protocol endpoints run outside the gateway pipeline, so `authn::ip::client_ip(peer, headers, trusted_proxies)` resolves it with the gateway's rule (api-gateway Decision 7): the TCP peer, or, when the peer is in `server.trusted_proxies`, the right-most hop that is not itself trusted, of the one header the proxies write: `X-Forwarded-For` by default, or RFC 7239 `Forwarded` `for=` (§5.2) when `identity.forwarded_header = "forwarded"`. Only that header is read, because a proxy that writes one passes a client's copy of the other through unchanged. Earlier hops are client-controlled and never used. All hops trusted → the left-most; an unparseable or obfuscated hop → the TCP peer. The test vectors are the same as the gateway's `IpRateLimit` tests, so the two cannot diverge silently; moving the function into `stube-sdk` is left to a later SDK change.

### 8. Secrets at rest and configuration

Signing private keys, TOTP secrets and upstream client secrets are sealed with core-foundation's `Sealer`; identity holds no key. Recovery codes (60 bits, too few to resist an offline search of a bare hash) are stored as `Sealer::derive("identity/recovery-code/v1", account_id).mac(normalized_code)`; login loads that account's at most ten unused rows and accepts the first for which `verify_mac` is true, so a master-key rotation keeps old codes valid and a database dump without the key file gives nothing to search against. The tag is per account, so one guess cannot be tested against every account at once. Core-foundation refuses to start when sealed rows exist and the key file is missing, so a missing volume never silently invalidates TOTP. `[identity]` (registered by identity) holds `household_creation` (`admins`|`anyone`, default `admins`), `household_purge_after_days` (default 30) and `forwarded_header` (`x-forwarded-for`|`forwarded`, default `x-forwarded-for`). `[server]` holds `public_url`, `data_dir`, `trusted_proxies` and `master_key_file`.

### 9. Key rotation

A background task wakes hourly, per algorithm (`EdDSA`, `RS256`): if no pending key exists (`activate_at > now`) and `now ≥ current.activate_at + 29 d`, it inserts one with `publish_at = now`, `activate_at = now + 24 h`. Signing uses the newest key with `activate_at <= now`; when a newer key activates, the previous one gets `retire_at = now` and `unpublish_at = now + 24 h`. On an empty table a key of each algorithm is created active immediately. The check runs in one `InstanceTx` with `SELECT … FOR UPDATE` on the newest key, so concurrent runs cannot insert two.

### 10. Login pages and CSRF

askama templates, one stylesheet, one static `webauthn.js`; CSP `default-src 'self'; frame-ancestors 'none'; form-action 'self' <registered redirect origins on consent>`. Pending authorization requests live in `sessions.pending`, keyed by a request id in the page URL. Returning from an interactive sign-in always shows the authorization page, even for a third-party `/api` request whose saved grant would otherwise skip consent: the sign-in form posts from a page whose `form-action` is `'self'`, and Chromium applies that policy to the redirects that follow the form submission, so a `303` straight from `/oauth/authorize` to a loopback client would be blocked. The authorization page then posts to `/oauth/authorize` and its own `form-action` names the origin of the validated redirect URI (or its scheme for a private-use redirect), while OAuth validates the full redirect URI separately, including the loopback port exception, so the confirmation can safely return the code and `state`. For that consent decision, returning from interactive sign-in is the presence of a parsed `stube_login` parameter in the request query, regardless of whether its signed marker is still within its ten-minute lifetime, so someone who takes longer than ten minutes to finish password or TOTP sign-in still sees the Allow page. The signed marker and its lifetime remain required only for the trust and freshness checks (`resumed`, `prompt=login`, `max_age` and the pending answer limit); an unsigned or expired marker grants no trust and can only add the confirmation page. The already-signed-in fast path without the parameter keeps skipping consent; `prompt=none` still answers silently from a saved grant, first-party "Continue as" and `/mcp` confirmation are unchanged. A household refusal that returns from interactive sign-in ends instead on a 403 page with one link to the same validated redirect URI carrying `error=access_denied`, which the person follows by clicking, so the default CSP stays unchanged. CSRF token = HMAC(session.csrf_secret, form id), plus `Origin` check. Upstream `state` and `nonce` are stored server-side and bound to a cookie set when the flow starts, `__Host-stube_fed_<id>` with an ID derived from the hash of `state`, so tabs do not overwrite each other; the callback requires the cookie its `state` names and clears only that one. A start drops the oldest beyond five, taking the order the browser sends them in (RFC 6265 §5.4). `/account/security` is the session-backed credential page used after setup, recovery codes and recovery links, and by people without a native app.

### 11. Sequencing and authorization checks

Groups 1–21 need only core-foundation and api-gateway. Household-management groups (household, members, invitations, join rules, service accounts, recovery audit) call `Authz::check` and carry `Requires: authorization group 7` ("Membership hooks, wiring and performance gate", which wires `Arc<dyn Authz>`). The link-token group carries `Requires: authorization group 1` ("Contracts in stube-sdk", which adds `LinkTokenIssuer`) and group 12 ("Share links: redemption", which implements `LinkLookup`). The MCP consent hook carries `Requires: mcp-host group 1` ("Contribution contract in stube-sdk", task 1.3 `ConsentExtension` with `needs_consent`). Events carry `Requires: jobs-and-events group 11` ("Event outbox"); the household purge also needs groups 13 ("Router and delivery lanes", subscribers and `lanes_passed`) and 6 ("Recurring jobs"). The `/api` token verifier is wired into the binary in group 14, after it is built.

Identity writes no tuples for roles: authorization derives `core/household` relations from `core.memberships`. Permissions on `core/household:<hh>`:

| endpoint                                     | permission                                           |
| -------------------------------------------- | ---------------------------------------------------- |
| `GET /household`, `GET /household/members`   | `view`, `view_members`                               |
| `PATCH /household`                           | `manage`                                             |
| `DELETE /household`                          | `delete`                                             |
| member role change / removal (member, guest) | `manage_members`                                     |
| grant or change `owner`/`admin`              | `manage_owners` (step-up for a promotion)            |
| invitations                                  | `manage_members` (`manage_owners` and step-up for owner and admin invites) |
| join rules                                   | `manage_join_rules`                                  |
| service accounts                             | `manage_service_accounts` (step-up for a new secret) |
| `GET /household/audit/recoveries`            | `view_audit`                                         |

Leaving the household needs only membership. `/api/v1/admin/*` checks the `instance:admin` scope plus the account's `instance_admin` flag, not `Authz`: `core/household` permissions model household roles, and authorization grants nothing for the flag. This deviates from R9's wording on purpose; an admin endpoint guarded by a household permission would let household owners administer the instance.

### 12. Data portability

Identity data lives only in Postgres; nothing lands on disk except the transient `<server.data_dir>/setup-token`. `GET /api/v1/me/export` returns the account's identity data as JSON. Credentials are not exportable; passkeys stay in the user's authenticator. Membership lists are plain JSON over the API, so a household can be rebuilt elsewhere by invitation.

### 13. Events and household purge

Published through `Events::publish(&mut HouseholdTx, …)` in the changing transaction (`source` = `/households/<hh>/core`): `dev.stube.core.household.created`, `dev.stube.core.household.deleted`, `dev.stube.core.membership.created`, `dev.stube.core.membership.updated`, `dev.stube.core.membership.removed` (also once per household on account deletion), `dev.stube.core.account.deleted` (once per household the account is or was a member of, so modules can delete what they still keep of it; data: `account`), and `dev.stube.core.token.revoked` (data: `sid`, `reason` ∈ `logout`, `reuse`, `family_revoked`, `pat_revoked`, `app_password_revoked`, `recovery`, `membership_removed`) in the household the token was bound to; `instance:admin` families have no household and emit none. Data carries global IDs, roles and sids only. Amendment: membership changes run in instance-scope transactions (an account deletion spans households), so identity publishes them through `stube_jobs::events::publish_instance`, which binds each event's household for the insert. SSE and MCP hosts close streams on `token.revoked` and `membership.removed`. Consumed: identity subscribes to its own `household.deleted` and runs the purge in `InstanceTx`: delete memberships, invitations, join rules, join blocks, consent grants, refresh families (and record their `sid`s as revoked), PATs and app passwords of that household. A recurring instance job hard-deletes a `core.households` row only when `deleted_at` is older than `household_purge_after_days` and `Events::lanes_passed(<household.deleted event id>)` is true (R68).

### 14. Problem types

Core slugs only: `validation` 400, `unauthenticated` 401, `step-up-required` 401, `household-required` 403 (household endpoints called with an `instance:admin` token), `forbidden` 403, `not-found` 404, `conflict` 409, `precondition-failed` 412, `rate-limited` 429. `/oauth/*` uses RFC 6749 error codes.

### 15. `stube admin token`

A subcommand of the `stube` binary in `stube-identity::cli`. It loads `stube.toml`, connects with `database.url`, opens an `InstanceTx`, checks the membership, unseals the active EdDSA key through `Sealer` and prints a JWT with `client_id` `stube-cli`, a fresh `sid` and a 10 min lifetime. It refuses `service`, `link` and `instance:admin`. The server need not run. mcp-host's verify extension uses it.

## Risks / Trade-offs

- [Hand-written authorization server] → OpenID conformance suite in CI, RFC 9700 checklist per PR, fuzz test on the token endpoint parser.
- [A stolen refresh token presented within 60 s of its rotation, before the successor is used, gets tokens instead of revoking the family] → bounded by Decision 5a: the other holder's access token stops, and its next refresh revokes the family. Until that refresh nothing reveals the thief, who can keep refreshing; if the app never refreshes again, the access lasts until the family's absolute expiry, up to 90 days after the sign-in. `stube_core` serialises refreshes per account and stores the new token before using it. Each retry is logged with the client and `sid`.
- [Instance-admin recovery is a takeover path] → stated in the spec; one hour, single use, authentication within 10 minutes (one confirmation covers every link made in that time), never for another administrator, revocable, ends browser sessions and refresh families so the real owner notices, audit entry for the household's owners and admins. It keeps the account's credentials, like the host-issued link: removing them would destroy a working passkey or phone backup whenever somebody only lost one device. Clients with an app password or an access token therefore stay connected.
- [A session opened by a recovery link outlives a promotion] → a web-made link dies when its account becomes an instance admin, but a sign-in it already opened would not. The route that sets the flag (task 24.1) must end that account's sign-ins in the same transaction.
- [Open DCR enables client spam] → per-IP limit, unverified badge, unused dynamic clients purged after 30 days, admins can delete clients.
- [CIMD fetch as SSRF vector] → resolver drops non-global addresses (incl. 0/8, 100.64/10, IPv4-mapped, NAT64), `no_proxy()`, port 443, no redirects, size/time limits, per-IP fetch limit, stored documents capped at 1000. A home LAN often has global IPv6, so the resolver also drops the instance's own interface addresses and their /64s (re-read per lookup) and the operator's `identity.egress_deny` networks (the delegated prefix, the router's public IPv4); listing the interfaces failing refuses the fetch.
- [Revoked access tokens live up to 30 s through the sid cache] → bounded by design (R35); local revocations update the cache immediately, so single-process deployments see no gap.
- [Account created by invitation commits in an `InstanceTx` before the membership's `HouseholdTx`; a crash in between leaves an account without membership] → the invitation is consumed only in the second transaction, so the person signs in and accepts again.
- [Per-request membership lookup] → one primary-key query per request; gives immediate removal.
- [A passkey flagged possibly cloned stops working for its legitimate owner too] → accepted; the owner deletes it (allowed even as the last credential) and signs in with another credential, a recovery code or an admin recovery link.
- [Claimed `https` redirect depends on the project domain `stube.dev` serving app-association files] → only the mobile apps use it, the instance itself stays self-contained, and desktop builds keep the private-use redirect without `instance:admin`.

## Migration Plan

- Forward-only, schema-only migrations in `server/crates/stube-identity/migrations/`, tracked as source `core/identity`, applied after `core/db`. One migration per task group that introduces tables. No down migrations.
- First deploy: no prior identity data; bootstrap runs on next start.
- Migration `0012_consent_grant_resource` (amends group 26, no data change): adds `consent_grants.resource` with every existing row defaulting to `legacy`, then re-keys the primary key to include it. Rows are kept, never deleted or reassigned, and no live row is rewritten into `api` or `mcp`, because the audience of an old grant cannot be proven. Its rollback is the one below; the previous binary does not understand the new key, so do not run it against a migrated database without restoring the backup.
- Web-made recovery links (group 38) need no migration: the audit entry of a link has the link's ID. An entry made before the update has its own ID, so its link, at most an hour old, finds it by account and time. A previous binary runs on this database but ignores `one_time_links.issued_by`, so an unused web-made link would outlive its maker's rights for up to an hour. Before starting it, stop the server and run `DELETE FROM core.one_time_links WHERE kind = 'recovery' AND used_at IS NULL AND issued_by IS NOT NULL;`.
- Migration `0018_refresh_retry` (group 39) adds two columns to `refresh_tokens` and one to `refresh_families`, with no data change. An older server refuses to start on a database with a migration it does not know, so rolling back means restoring the backup taken before the upgrade, as below.
- Rollback: restore the pre-upgrade database backup and run the previous binary. Later destructive schema changes use expand/contract across two releases.

## Review findings not adopted

- Requiring a household owner to co-approve admin recovery (review #2, option b): rejected. In a family instance the admin is often the only adult able to help; the spec instead states the takeover openly and makes it visible to household owners and admins.
- A refresh-token reuse grace period: first rejected, then adopted with limits (Decision 5a, #1358).
