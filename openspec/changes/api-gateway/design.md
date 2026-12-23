# Design

## Context

Today `server/crates/stube/src/lib.rs` builds a bare axum `Router` with `/healthz` and `/.well-known/stube`. `core-foundation` (change 1, the only hard dependency) provides: `Principal`, `Role`, `AccountId`, `TokenVerifier`, `AppPasswordVerifier` (R20, R60); `ModuleCtx::begin(&TxScope) -> HouseholdTx` and `InstanceTx` (R21); the RLS helpers `core.enable_tenant_isolation` / `core.enable_instance_scope(regclass, cmds)` (R22); the typed `Contributions` registry (R25) and the `CoreModule` pseudo-module (R26); the `Sealer` service with `derive(purpose, context) -> DerivedKey` (R27, R59); `core.households` with `deleted_at`; `core.household_modules` (R51); the well-known claim registry (R54); the core problem registry (R11); sectioned configuration. This change builds the HTTP surface on those. `identity` (3) later supplies the production `TokenVerifier`, app passwords (R55) and `core.memberships`; `authorization` (4) supplies `Authz::acl_epoch`. Motivation: proposal.md.

Constraint: modules depend on `stube-sdk` (plus pure helper crates, R58). Everything a handler touches lives in `stube-sdk`; `stube-gateway` holds layers and storage.

## Goals / Non-Goals

**Goals:**

- One pipeline for core routes, module REST routes and module protocol routes, driven by one route table.
- Route metadata, OpenAPI composition and the route/document parity check read the same table; unknown routes fail closed.
- Gateway testable end to end without identity or authorization, using fakes.

**Non-Goals:**

- Multi-process coordination of rate limits.
- Per-module custom middleware; modules get route-level metadata only.
- Implementing any protocol (WebDAV, CalDAV); the gateway only mounts and authenticates protocol routes.

## Decisions

### 1. Crate split

| Crate           | Adds                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `stube-sdk`    | `http` module: `FromRequestParts` for core-foundation's `Principal` and `Option<Principal>`, `HouseholdPrincipal` (403 `household-required` when `household_id` is `None`); `IntoResponse for Problem`; `RouteSpec`, `ProtocolSpec`, `RouteMeta`, `ScopeLevel`, `IdempotencyMode`, `AuthMethods`, `ErrorFormat`, `Deprecation`; `ETag`, `IfMatch`, `IfNoneMatch`, `NotModified`; `Page<T>`, `PageRequest`, `Cursors` service; `Changes` service, `SyncState` (opaque, sealed), `ChangeKind`, `ChangeFilter`; `Idempotency` trait. New deps: `http`, `futures`, `utoipa` with `macros` (R65), re-exported as `stube_sdk::openapi`. |
| `stube-gateway` | Route table, layers, OpenAPI composition, `PgIdempotency`, `PgChanges`, `SealedCursors`, rate limiter, migrations, `[server.cors]` and `[server.rate_limit]` config sections (R45). Deps: `tower-http`, `utoipa`, `sha2`, `hkdf`, `base64`.                                                                                                                                                                                                                                                                                                                                                      |
| `stube`         | `app()` calls `stube_gateway::build(...)`; `stube openapi` subcommand; registers verifiers.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

`Principal`, `Role`, `AccountId`, `TokenVerifier` and `AppPasswordVerifier` are not defined here (R20, R60).

### 2. Route table

Modules and `CoreModule` add contributions (R25):

```rust
#[non_exhaustive]
pub struct RouteSpec {        // REST, under /api/<owner>/v<major>/ (core: /api/v<major>/)
    pub major: u16, pub method: Method, pub path: &'static str,   // path relative to the version root
    pub handler: MethodRouter<ModuleCtx>, pub op: utoipa::openapi::path::Operation,
    pub components: utoipa::openapi::Components, pub meta: RouteMeta,
}
#[non_exhaustive]
pub struct ProtocolSpec {     // under /dav/<module>/ only; any method; not documented
    pub path: &'static str, pub methods: ProtocolMethods /* Any | Only(Vec<Method>): MethodFilter cannot name PROPFIND */,
    pub handler: MethodRouter<ModuleCtx>, pub meta: RouteMeta,
}
#[non_exhaustive]
pub struct RouteMeta {
    pub scope: ScopeLevel,                 // Read | Write (REST default from method) | ByMethod (protocol default:
                                           //   Read for GET, HEAD, OPTIONS, PROPFIND, REPORT; Write otherwise)
    pub extra_scopes: Vec<String>,         // e.g. core:admin (R46)
    pub body_limit: usize,                 // default 1 MiB
    pub streaming: bool,                   // no buffering, no timeout
    pub timeout: Duration,                 // default 30 s
    pub idempotency: IdempotencyMode,      // Replay | ReplaySealed | None (protocol routes: None, enforced)
    pub auth: AuthMethods,                 // REST: Bearer; protocol: Bearer | AppPassword
    pub error_format: ErrorFormat,         // Problem (REST, enforced) | Raw (protocol, enforced)
    pub deprecation: Option<Deprecation>,  // Deprecation::new(since, sunset: Option<_>)?.with_link(url).with_sunset_link(url)
}
```

`RouteMeta::rest(&method)` and `RouteMeta::protocol()` give the defaults; modules adjust them with `with_*` builders, since the struct is `#[non_exhaustive]`. The contribution kinds are `rest-route` and `protocol-route`; the gateway registers their validators (group 3).

`stube_gateway::RouteTable` is built once at startup from all contributions: keyed by matched path template, each holding a method map `Method -> (owner, RouteMeta)`. The gateway registers each handler on the axum router at its full path. Inner layers (section 3) read `MatchedPath` and look up the path first, then the method: a known path with an unregistered method gets 405 `method-not-allowed` with `Allow` listing the registered methods; a matched path with no entry at all gets 500 `internal`; in both cases the handler is never called (fail closed). Startup rejects: module ids matching `v[0-9]+`, protocol paths outside `/dav/<own-id>/`, two specs for the same (method, path), `Raw` on REST or `Problem`/idempotency on protocol routes, and `streaming: true` together with `idempotency: Replay` or `ReplaySealed` (a streamed body can be neither fingerprinted nor stored).

Well-known (R54): the gateway serves each registered claim as `301` with `Location` to the claimed protocol path for `GET`, `HEAD` and `PROPFIND` (RFC 6764 §5). The registry itself (duplicates, core-owned names) is core-foundation's.

WIT mapping: a WASM module exports `wasi:http/incoming-handler` and `routes: func() -> list<route-spec>` where `route-spec` is a record of method, path, the operation as JSON and the metadata fields; the host builds `RouteSpec`/`ProtocolSpec` and dispatches to the component's handler. All fields are plain data.

### 3. Pipeline order

Outer layers wrap the whole router (run for every request, matched or not). Inner layers are added with `Router::layer`, so they run after routing, with `MatchedPath` and the table entry available.

```
 request
   │  ── outer ──
 1 SetRequestId / PropagateRequestId   X-Request-Id (inbound if valid, else UUIDv7)
 2 Trace                               span http.request {request_id, http.route, status}
 3 Cors                                [server.cors]; preflight answered here; allow/expose lists per spec
 4 Compression + ETagCoding            zstd/br/gzip; DefaultPredicate skips SSE, images, <1 KiB; "v" -> "v-gzip"
 5 ErrorRendering + CatchPanic         by table entry: Problem routes -> problem+json (5xx: fixed internal, 4xx: slug by status, body dropped); Raw routes -> pass handler errors, pipeline errors as empty bodies
   │  ── inner (per matched route) ──
 6 RouteLookup                         MatchedPath -> method map -> RouteMeta; unknown method -> 405; no entry -> 500
 6a Deprecation                        Deprecation/Sunset/Link headers on every response of a matched (path, method), rejections included (not a 405: no method matched)
 7 IpRateLimit                         per IP (/64 for IPv6) -> 429, before any credential work
 8 BodyLimit                           Content-Length check -> 413; else body wrapped with a counting limit
 9 Authenticate                        Bearer -> TokenVerifier; Basic -> AppPasswordVerifier (protocol routes only) -> 401
10 PrincipalRateLimit                  per (account|link, client) and per-account aggregate -> 429, before any 403
11 RequireScope                        <owner>:read|write + extra_scopes -> 403
12 HouseholdBinding                    household active, membership, module enabled for household -> 401 / 404
13 Idempotency                         household principals, RouteMeta.idempotency != None
14 (Deprecation moved to 6a)
15 Timeout                             RouteMeta.timeout (default 30 s) unless streaming -> 500 internal
   │
 handler: Principal extractor, ctx.begin(&TxScope::from(&principal)) -> HouseholdTx, Authz::check
```

Why: request id, CORS and error rendering outermost so every response, including fallbacks and 429s, carries them. Compression outside idempotency so stored bodies are uncompressed. Deprecation right inside the lookup so the pipeline's own rejections (403, 429) of a deprecated route carry its headers too (spec: errors keep `Deprecation`). IP limit before body reading and authentication so a token flood costs no database query (review finding 6). Timeout innermost so the idempotency layer sees the timed-out response and discards the record, and so a request never outlives its 60 s lock.

### 4. Problem types and error rendering

This change adds no slugs; it uses core-foundation's registry (R11): `validation` 400 (malformed JSON, cursor, `Idempotency-Key`, `max_changes`), `unauthenticated` 401 (missing/rejected credentials, revoked membership, deleted household, app password on `/api`), `forbidden` 403 (scope), `household-required` 403, `not-found` 404 (unmatched, module not installed or disabled for household), `method-not-allowed` 405, `conflict` 409 (key in flight), `cannot-calculate-changes` 410, `precondition-failed` 412, `payload-too-large` 413, `idempotency-key-reused` 422, `rate-limited` 429, `internal` 500 (panic, timeout, missing route metadata, any handler 5xx). New response header: `Idempotency-Replayed: true`.

Rendering rule on `Problem` routes: a response that is already `application/problem+json` passes unchanged; any other status ≥ 400 has its body dropped and replaced by the problem for its status (5xx → `internal` with no `detail`). The router's `fallback`, `method_not_allowed_fallback` and `CatchPanic` from core-foundation stay; this layer adds the body-dropping rule.

### 5. Authentication

`Authenticate` holds `Arc<dyn TokenVerifier>` and `Arc<dyn AppPasswordVerifier>`, both core-foundation traits; identity implements them (groups cited in tasks 18).

Dispatch: `Bearer` → `TokenVerifier`; `Basic` → `AppPasswordVerifier` only when `RouteMeta.auth` contains `AppPassword` (protocol routes), else 401; none → anonymous. Rejections → 401; REST: `WWW-Authenticate: Bearer error="invalid_token"`; protocol: `Basic realm="stube"` and `Bearer`. Signature, audience, lifetime and revocation checks are the verifier's job. A header the gateway cannot parse (unknown scheme, empty bearer, bad Basic encoding) is 401 with `error="invalid_request"`; a verifier answer with a 5xx status passes as it is, every other refusal becomes the 401 above; a verifier gets 10 s before the request is 500 `internal`. Extra scopes must be RFC 6749 scope tokens (startup check), so the 403 `insufficient_scope` challenge can name the missing ones. `stube` fails startup if either verifier is missing; until identity lands it registers `DenyAll` implementations. Tests use `FakeVerifier` mapping strings to principals or problems.

### 6. Household binding and module enablement

For a principal with `household_id`, one `InstanceTx` query (cached per (household, account) for 30 s):

```sql
SELECT h.deleted_at IS NULL
       AND NOT EXISTS (SELECT 1 FROM core.household_settings s
                       WHERE s.household_id = h.id AND s.suspended_at IS NOT NULL) AS active,
       ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM core.memberships m
                                    WHERE m.household_id = h.id AND m.account_id = $2)) AS member
FROM core.households h WHERE h.id = $1;
```

`$2` = the principal's account id for every kind but `Link` (users, agents and service accounts all have membership rows); NULL for links; a non-link principal without an account is refused with the same 401. Suspension (identity's `household_settings`) is checked here as well as in identity's verifiers. No row, `!active` or `!member` → 401 `unauthenticated` (`invalid_token`). For a module route (owner other than `core`), the layer then asks core-foundation's `HouseholdModules::is_enabled(household, owner)`; `false` → 404 `not-found` (bare on protocol routes). That service owns the rule (instance switch, household choice, `default_enabled`) and its 5 s cache, so a toggle is seen within the 5 s that core-foundation promises; caching it here for 30 s would break that bound. The membership clause lands in group 18 (after identity creates `core.memberships`) and is unconditional from then on; before that, group 7 ships the query without it (review finding 13: no runtime `to_regclass` switch). The layer inserts `Principal` into extensions and sets no session state; handlers build a `TxScope` from the principal (R21).

### 7. Rate limiting

Keyed GCRA (a small in-crate implementation: a key's state is one arrival time), in memory, `[server.rate_limit]` (`ip`, `ip_unauthenticated`, `client`, `account`, each `{ per_minute, burst }`):

| Bucket                       | Key                                | Default                |
| ---------------------------- | ---------------------------------- | ---------------------- |
| ip (layer 7)                 | IPv4 address; IPv6 /64             | 12,000/min, burst 5000 |
| ip_unauthenticated (layer 9) | IPv4 address; IPv6 /64             | 300/min, burst 60      |
| client (layer 10)            | (account_id or link_id, client_id) | 6000/min, burst 2400   |
| account (layer 10)           | account_id                         | 12,000/min, burst 4800 |

`ip` is only a flood guard. Its size follows from use, not from what an attacker may try: a month of 1,000 photos is 1,000 thumbnail requests, and four people behind one home address may scroll at once. `client` and `account` follow from backup: two phones of one person share both, because the client is the app and not the device, and photos the server already has cost two quick requests each. A phone handles two photos at once; at 100 ms per photo that is 40 requests a second, and the limits leave room for 50 on each of two phones. Guessing is limited by `ip_unauthenticated`, which the authentication layer charges by outcome:

| Request | Charged to `ip_unauthenticated` | When that bucket is empty |
| --- | --- | --- |
| no credential, or an unreadable one | yes, before it is served | 429 |
| share-link redemption, whatever credential it carries | yes | 429 |
| access token, forged or for another resource | yes, by its signature alone | 429, without a lookup |
| access token, signed by this server but expired | no | 401, so the client refreshes |
| any credential accepted lately, except a share-link token | no | verified and served |
| access token this server signed, not seen lately, and every share-link token | before the lookup; refunded if valid | from a reserve of 60/min, burst 60, for signed tokens only; then 429 without a lookup |
| personal access token, app password or web session, not seen lately | before the check; refunded if valid | from another reserve of 60/min, burst 60; then 429 without a lookup |
| a check of the last two that fails on the server's side (5xx) or times out | yes | as above |
| app password that identity's own throttle did not look at (429) | yes, unless accepted lately | the throttle's 429 is passed on |

The signature of an access token is always checked, because that takes the cached keys and no database read. One request at a time reads the keys again after 60 s; the others use the old ones meanwhile, and so does everybody while the read fails. That ends 120 s after the last successful read, so a removed key verifies at most two minutes longer. After a failed read the next one waits a second. `TokenVerifier::check_signature` tells the gateway whether a bearer is forged, expired, signed or has no signature at all; the last is the default, so a verifier that does not implement it has all its tokens treated as costly. A signed token may still be revoked, which takes a lookup, as refusing the other credentials does. These lookups are handled in `ratelimit/lookup.rs`:

- **Charged first, refunded if valid.** Charging after the refusal would forgive everything that is checked at the same moment, for as long as checks are slow. A check that fails on the server's side or times out keeps its charge, or an overloaded database would make the flood free. A check that counts runs in a task of its own and is settled there, so it keeps its turn and its charge until the end when the client hangs up, and a valid credential still gets its refund. Otherwise somebody with a public share link could hang up early again and again and use up what new access tokens at that address need. A refund gives back only what has not drained of the check's own charge, so a slow check takes nothing from the requests counted after it.
- **At most eight checks at a time per address.** This keeps a flood from taking the database pool, and keeps a browser's first parallel requests from using up the budget before the first of them is refunded. Others wait up to a second.
- **Accepted credentials are exempt** from the budget and the queue for 10 minutes after their last use. Up to 10,000 are held, as SHA-256 digests in memory. They are verified all the same, and a refusal ends the exemption. Share-link tokens are not held, because anybody can redeem a public link any number of times and push the others out. So a tab with a dead session cannot lock out the other sessions at its address.
- **Signed tokens have their own reserve and turns.** An app gets a new access token every ten minutes, so it is regularly one the server has not seen. Cookies and tokens that anybody can make up cannot use up this reserve; only somebody who holds a revoked token of this server can, for as long as that has not expired.

What remains: while a flood keeps both budgets of an address empty, a credential the server has not seen lately, such as a session that was just signed in, can get 429 until a check comes free. A signed-in app is affected only while somebody at its address floods with a revoked token that has not expired, for at most ten minutes per token.

A route that accepts a secret in its body sets `RouteMeta::counted_per_address` (module contract 1.11). Share-link redemption does: each one may cost an Argon2 hash, and with a valid token attached it would otherwise count only for that token's client.

The principal limit runs before the scope and household checks, because those read the database and a client could otherwise send any number of requests that end in 403. The MCP endpoint, which authenticates by itself, gets the two per-IP limits through `ip_limited`. That checks a token not accepted lately once by itself, because the answer may take as long as a tool call and its status does not tell whether the token or the tool failed. A check that fails on the server's side is a 500 there.

Identity's sign-in throttles (identity §7) are separate and unchanged. Behind a reverse proxy missing from `[server] trusted_proxies`, every visitor has the proxy's address and shares both per-IP buckets: one visitor's failed requests can then refuse everybody's anonymous requests and credentials not seen lately. The setting must list the proxy's single address: a whole Docker network includes the bridge gateway, under which direct visitors can appear and then choose their address with `X-Forwarded-For`.

Client IP: socket peer unless in `[server] trusted_proxies`, then the right-most untrusted hop of the forwarding header (`X-Forwarded-For`, or `Forwarded` per `identity.forwarded_header`); the server passes identity's `ClientIpConfig` so both count a client the same way. A principal with neither account nor link is not counted per principal. Responses carry `RateLimit-Policy` / `RateLimit` (draft-ietf-httpapi-ratelimit-headers); 429 adds `Retry-After`. Idle keys evicted every minute; the ip map is bounded at 100 000 keys (oldest evicted first).

### 8. Idempotency

Trait in `stube-sdk` (shared with mcp-host):

```rust
pub struct IdemKey<'a> { pub principal: &'a Principal, pub key: &'a str, pub fingerprint: [u8; 32], pub sealed: bool }
pub enum IdemBegin { Execute(IdemTicket), Replay(StoredResponse) }   // 409 / 422 come back as Err(Problem)
pub struct StoredResponse { pub status: u16, pub headers: Vec<(String, String)>, pub body: Bytes }
pub trait Idempotency: Send + Sync {
    fn begin<'a>(&'a self, k: IdemKey<'a>) -> BoxFuture<'a, Result<IdemBegin, Problem>>;
    fn complete<'a>(&'a self, t: IdemTicket, r: &'a StoredResponse) -> BoxFuture<'a, Result<(), Problem>>;
    fn abandon(&self, t: IdemTicket) -> BoxFuture<'_, ()>;
}
```

`IdemTicket` is opaque to callers; the implementation stores its row key, `lock_token` and (for sealed routes) the in-memory key value in it and downcasts them back. Callers without a household never reach it (the layer skips; `begin` returns `Problem` `household-required` defensively).

Migration `core/stube-gateway 0001_idempotency_keys.sql` (forward-only, R23):

```sql
CREATE TABLE core.idempotency_keys (
    household_id uuid        NOT NULL,
    principal_id uuid        NOT NULL,          -- account id, or link uuid for Link principals
    client_id    text        NOT NULL,
    key_hash     bytea       NOT NULL CHECK (octet_length(key_hash) = 32),   -- SHA-256 of the key value
    fingerprint  bytea       NOT NULL CHECK (octet_length(fingerprint) = 32),
    state        text        NOT NULL CHECK (state IN ('in_flight', 'completed')),
    lock_token   uuid,
    locked_until timestamptz,
    sealed       boolean     NOT NULL DEFAULT false,
    status       smallint,
    headers      jsonb,
    body         bytea,                         -- plaintext, or AEAD ciphertext when sealed
    created_at   timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL DEFAULT now() + interval '24 hours',
    PRIMARY KEY (household_id, principal_id, client_id, key_hash),
    CHECK (state = 'completed' OR (lock_token IS NOT NULL AND locked_until IS NOT NULL)),
    CHECK (state = 'in_flight' OR status IS NOT NULL)
);
CREATE INDEX idempotency_keys_expires_at ON core.idempotency_keys (expires_at);
SELECT core.enable_tenant_isolation('core.idempotency_keys');
SELECT core.enable_instance_scope('core.idempotency_keys', ARRAY['SELECT', 'DELETE']);
```

Fingerprint (REST): SHA-256 over length-prefixed fields (u32 BE length, bytes): method, percent-decoded path, raw query, lowercased `Content-Type`, `If-Match` (empty if absent), body. mcp-host supplies its own (tool name + canonical arguments).

`begin`, in one `HouseholdTx`:

1. `INSERT … VALUES (…, 'in_flight', lock_token = gen, locked_until = now() + 60 s) ON CONFLICT DO NOTHING RETURNING lock_token` → `Execute`.
2. Else `SELECT … FOR UPDATE`. Expired (`expires_at < now()`) → delete, go to 1. Fingerprint differs → 422 `idempotency-key-reused` (checked before any takeover). `completed` → `Replay` (unseal if `sealed`). `in_flight` and `locked_until > now()` → 409 `conflict`. `in_flight` with lapsed lock → `UPDATE SET lock_token = new, locked_until = now() + 60 s` → `Execute`.

`complete`: `UPDATE … SET state='completed', status, headers, body, sealed, lock_token = NULL WHERE <pk> AND lock_token = $t`; zero rows → the ticket was superseded, ignore. `abandon` (5xx, panic, timeout, body > 1 MiB): `DELETE … WHERE <pk> AND lock_token = $t`. The 30 s request timeout (section 3) is below the 60 s lock, so a live request cannot lose its lock.

Sealing (R29, R59): for `ReplaySealed` routes, `body` = `Sealer::derive("stube/idempotency/v1", household ‖ principal ‖ client ‖ key value).seal(plaintext, aad = PK)`; `derive` is HKDF-SHA256 over the current master key version, and the AEAD is the `Sealer`'s. The key value is never stored (only `key_hash`), so a dump plus the master key still cannot decrypt without the client's key. Headers of sealed responses are stored except `Location` when the route marks it secret (invitation URLs are returned in the body, so this does not arise today).

Expiry: a gateway task deletes `expires_at < now()` rows in batches of 1000 every 10 min in an `InstanceTx`. Household purge (R40): a `dev.stube.core.household.deleted` subscriber deletes the household's rows in an `InstanceTx` (group 20).

### 9. Conditional requests

`ETag::strong(version: u64)` renders `"<version>"`. The compression layer rewrites a strong ETag `"v"` to `"v-<coding>"` when it encodes the body (distinct strong validators per representation, RFC 9110 §8.8.3). `IfMatch`/`IfNoneMatch` strip a trailing `-zstd`, `-br` or `-gzip` before comparing, so validators from compressed reads work for writes. Handlers call `IfMatch::check` after `Authz::check` (404 before 412). `IfMatch::check_missing` covers creates by `PUT` (any `If-Match` is 412). `IfNoneMatch` answers a match with 304 on `GET`/`HEAD`, echoing the tag the client sent so a cached compressed copy is refreshed, and with 412 on other methods (RFC 9110 §13.1.2). `ETag::new` accepts content-derived opaque tags (hashes) and `ETag::parse` reads a strong response tag back for the compression layer.

### 10. Sealed cursors (R30)

`Cursors` service (registered by the gateway, reached via `ctx.cursors()`; also used by core crates for search, activity, jobs, shares and `list_objects`):

```rust
fn seal(&self, p: &Principal, op: &str, query_fp: [u8; 32], keyset: &serde_json::Value) -> Result<String, Problem>; // internal when sealing fails
fn open(&self, p: &Principal, op: &str, query_fp: [u8; 32], cursor: &str) -> Result<serde_json::Value, Problem>; // 400 validation
```

Ciphertext = `Sealer::derive("stube/cursor/v1", household).seal({"v":1,"k":keyset}, aad = (account or link id, household, op, query fingerprint))`; base64url without padding. Handlers pass the keyset of the last item they returned, so a cursor never encodes an unseen position. `query_fp` is SHA-256 of the canonical query parameters other than `cursor` and `limit`. `PageRequest { cursor, limit }`: default 50, clamped to 1..=200 (`limit=0` returns one item); `limit` also parses from a string so it survives `#[serde(flatten)]` in a module's query struct.

### 11. Changes (R31)

Owned tables (migration `0002_changes.sql`):

```sql
CREATE TABLE core.change_counters (
    household_id uuid NOT NULL, collection text NOT NULL, seq bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (household_id, collection));
CREATE TABLE core.change_log (
    household_id uuid NOT NULL, collection text NOT NULL, seq bigint NOT NULL,
    object_id text NOT NULL,                          -- global ID
    kind smallint NOT NULL CHECK (kind IN (1, 2, 3)),  -- created, updated, destroyed
    committed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, collection, seq, object_id));
SELECT core.enable_tenant_isolation('core.change_counters');
SELECT core.enable_tenant_isolation('core.change_log');
SELECT core.enable_instance_scope('core.change_log', ARRAY['SELECT', 'DELETE']);
SELECT core.enable_instance_scope('core.change_counters', ARRAY['SELECT', 'DELETE']);  -- household purge
```

`collection` is `<module>/<type>:<uuid>` or `<module>/<name>`. `Changes::record(&mut HouseholdTx, collection, &[(GlobalId, ChangeKind)])` runs `INSERT … ON CONFLICT DO UPDATE SET seq = seq + 1 RETURNING seq` on the counter row, then inserts the entries with that seq. The row lock is held until commit, so sequence numbers become visible in commit order and a reader can never pass an uncommitted lower seq (one seq per transaction per collection). Trade-off: writers to one collection serialize on that row.

`Changes` also has `state(&mut HouseholdTx, principal, collection) -> Result<SyncState, Problem>` (async) for list responses. `ChangeFilter::visible`/`was_visible` return the visible subset of the ids. The SDK's `SyncPosition { epoch, seq }` encodes and decodes the plaintext; `SyncState` is the opaque wire string. `SyncState` is sealed like a cursor: `Sealer::derive("stube/sync-state/v1", household).seal({"v":1,"e":acl_epoch,"s":seq}, aad = (account or link id, household, collection))`, base64url without padding. A client cannot read the epoch or splice a smaller seq, and a state issued to one principal or collection does not open for another. The AEAD nonce is random, so two states for the same position differ: states are opaque and not comparable (a deliberate departure from RFC 8620's SHOULD that an unchanged state keeps its value). A client treats a `StateChange` for a collection as a trigger to call `/changes`, never compares state strings, and keeps the latest `new_state`. `Changes::since(&mut HouseholdTx, principal, collection, state, max, filter: &dyn ChangeFilter)`: `max` < 1 → 400 `validation`; a state that does not open under that AAD (forged, tampered, another principal's, another collection's), or epoch ≠ `Authz::acl_epoch(tx)`, or seq < oldest retained seq → 410 `cannot-calculate-changes` (RFC 8620 §5.2 `cannotCalculateChanges`: the client full-resyncs, which it would also do for an unknown state); then it reads whole seq groups in order until adding the next group would exceed `max` (`has_more = true`); if the first group alone exceeds `max` → 410. Folding follows RFC 8620 §5.2. The caller must have `view` on the collection (module handler checks, 404 on deny).

Per-object filtering: after folding, `since` passes the `created` and `updated` ids to `ChangeFilter::visible(tx, principal, ids)`, the same per-object `view` check that list pagination and object resolution use, and drops the rest. Destroyed ids go to `ChangeFilter::was_visible(tx, principal, ids)`, which answers whether the principal could view each object immediately before its deletion; ids it could not view are dropped. Filtering happens after truncation, so `has_more` and `new_state` still follow seq groups and a page may hold fewer than `max` ids. Visibility is the objects' current one: an object created in one page and destroyed in a later one is dropped from the first (it no longer exists) and may then appear in the later page's `destroyed`; clients ignore `destroyed` ids they do not hold, as RFC 8620 §5.2 allows. A hidden object therefore never shows up in any of the three arrays, whether it was created, updated or destroyed, matching the `not-found` it gets from object resolution. The production filter (group 19) is `AuthzChangeFilter`, which lives in `stube-sdk` because it needs only the `Authz` trait, so a module builds it as `AuthzChangeFilter::new(ctx.authz()?)`; the gateway's `AuthzEpoch` adapts `Authz::acl_epoch` for `PgChanges`. `visible` is `Authz::check(view)`, and `was_visible` checks `view` against the tuples authorization retains for a destroyed object for the change-log retention window (they no longer affect `check`, `list` or `explain` of live objects). Because `remove_object` bumps `acl_epoch`, a delete that removes tuples also resets every state of the household, so clients learn of it by resyncing; `destroyed` deltas come from deletes that keep tuples (Files' trash, with its own filter), and `was_visible` still answers safely if an epoch source does not reset. The `acl_epoch` reset still covers what a delta cannot express: a visibility-changing tuple write bumps the epoch, so an object newly shared with the caller (not `created` in the log) and one whose share was revoked (not `destroyed` in the log) reach the client through the forced full resync. Retention: entries older than 30 days are deleted by the sweeper (`InstanceTx`). Reading `acl_epoch` may fold an expired share into it (a write that locks the household's revision row), so handlers commit the transaction that issued a state or delta, take tuple writes and `state` before `record`, and record last.

### 12. Versioning and deprecation

Major version in the path only. `RouteMeta.deprecation = Some(Deprecation { since, sunset, link })` (Unix seconds) drives `Deprecation: @<unix>`, `Sunset: <IMF-fixdate>`, `Link: <url>; rel="deprecation"` and `deprecated: true` in the document. Building a `Deprecation` with `sunset - since < 180 days` fails startup. So does a deprecation or sunset link that is not an absolute URL fit for a `Link` header (printable ASCII, no spaces, `<` or `>`).

### 13. OpenAPI generation and composition

Choice: `utoipa` 5 types; modules describe operations with `#[utoipa::path]`/`ToSchema` and put the resulting `Operation` and `Components` into their `RouteSpec`. Rejected: `aide`, `poem-openapi`, `dropshot` (other stacks), hand-written YAML (drifts).

`compose(table, enabled: impl Fn(&str) -> bool, version)`:

1. Core operations, `GET /.well-known/stube`, `servers: [{"url": "/"}]`, `info.version = version`.
2. For each REST `RouteSpec` whose owner is enabled: full path, tag = owner, merge components; same name with unequal content → startup error naming both owners.
3. Conventions: `Idempotency-Key` parameter where `idempotency != None`; `Problem` responses 401, 403, 429 (+ 422 on unsafe methods); `openIdConnect` scheme at `/.well-known/openid-configuration`; per-operation scopes from `RouteMeta`; `deprecated`.
4. Parity: every REST table entry has an operation and vice versa (same table, so this checks the composition code itself); protocol specs are excluded.
5. Serialize via `serde_json::Value` with `BTreeMap` maps, pretty, trailing `\n`.

Served: `compose(table, instance_enabled, CARGO_PKG_VERSION)`. `stube openapi`: `compose(table, |_| true, "0.0.0-dev")` (R33), so release-please version bumps never change `server/openapi.json`. The discovery document's `links.openapi` is `/api/openapi.json`.

### 14. Dart client generator

Choice: in-repo generator `clients/tools/stube_api_gen` (Dart CLI) emitting plain Dart on `package:http`, no `build_runner`, plus a hand-written runtime in `stube_api/lib/src/runtime/`. Rejected: openapi-generator `dart-dio` (JVM, `built_value` + `build_runner`, poor 3.1 `null` union handling, conventions need template forks); `swagger_parser` (`retrofit`/`json_serializable` codegen, same conventions gap).

Supported shapes, taken from utoipa 5 output: `$ref`; objects (`properties`, `required`, `additionalProperties`); arrays; string enums; nullable primitives `type: [T, "null"]`; nullable refs `oneOf: [{"type":"null"}, {"$ref"}]`; externally tagged enums (`oneOf` of single-required-property objects, no discriminator) → sealed class keyed by property name; internally/adjacently tagged enums (`oneOf` + `discriminator`, or a shared `const` tag property) → sealed class; untagged `oneOf` of distinct primitive types; `allOf` of refs with disjoint properties; formats `date-time`, `uuid`, `binary`, `int64`. Anything else fails with its JSON pointer.

Fixtures come from real utoipa output: a test-only crate `server/crates/stube-openapi-fixtures` declares representative Rust types (Option<Ref>, externally/internally tagged enums, nested generics) and its test writes `clients/tools/stube_api_gen/test/fixtures/utoipa.json`; `api-check` diffs it like the main document, so a utoipa upgrade that changes shapes fails CI until the generator handles it.

### 15. Build and CI

```make
openapi:
	cargo run -q -p stube --locked -- openapi > server/openapi.json
	cargo test -q -p stube-openapi-fixtures --locked -- --ignored write_fixture
api-client: openapi
	cd clients && dart run stube_api_gen ../server/openapi.json packages/stube_api/lib/src/generated
	cd clients && dart format packages/stube_api/lib/src/generated
api-check:
	# generate document, fixture and client into $(mktemp -d), diff -ru against the committed files
check: rust-check dart-check api-check
```

CI: new job `api` (Rust + Dart, rust-cache) runs `make api-check`; `ci.needs` = `[rust, dart, api]`; actions SHA-pinned.

### 16. Data, events, portability

Owned tables: `core.idempotency_keys` (transient), `core.change_counters`, `core.change_log` (sync metadata). None is user content; all are excluded from exports (R56) and rebuildable or disposable. Nothing lands on disk at runtime; the repository gains `server/openapi.json`. CloudEvents emitted: none. Consumed: `dev.stube.core.household.deleted` (purge of all three tables, `InstanceTx`).

## Risks / Trade-offs

- [Record and handler effects commit separately] → crash after the handler's commit but before `complete` leaves `in_flight`; a retry after 60 s re-executes. Handlers that create objects should accept client-supplied ids where cheap.
- [Replay ignores permission changes after the original request] → bounded by 24 h; the principal already received that response.
- [Change counter row serializes writers per collection] → collections are per folder/album/calendar, so contention is per collection, not per household.
- [Any ACL change forces a full resync of every collection in the household] → simple and leak-free; authorization only bumps `acl_epoch` on visibility-relevant writes.
- [Per-object filtering costs one batched `view` check per `/changes` page] → bounded by `max_changes`; the same check list pages already pay.
- [`has_more` pages may hold fewer than `max_changes` ids after filtering] → clients follow `has_more`, as RFC 8620 §5.2 allows.
- [Membership/enablement cache] → revocation and module disabling take effect within 30 s.
- [In-memory rate limits per process] → single-node target.
- [Hand-rolled generator] → shapes pinned by real-utoipa fixtures, loud failures.

## Migration Plan

1. Land `stube-sdk` additions, then gateway migrations `0001_idempotency_keys`, `0002_changes` (forward-only, R23) via core-foundation's runner.
2. Switch `stube::app()` to the gateway with `DenyAll` verifiers; `/healthz` and `/.well-known/stube` unchanged.
3. Commit `server/openapi.json` and `stube_api`; enable the CI job.
4. Group 18 adds the membership clause and wires identity's verifiers; group 19 wires `acl_epoch`; group 20 adds the purge subscriber.

Rollback: restore the pre-upgrade database backup and run the previous binary (R23). The new tables hold no user data, so losing them on rollback is harmless.

## Review findings not adopted

- Finding 12 suggested weakening ETags on compression. Weak validators never match `If-Match` (strong comparison), which would break writes after compressed reads; per-coding strong ETags satisfy RFC 9110 §8.8.3 and keep conditional writes working.
- Finding 5 suggested filtering by visibility; it is now adopted (security review of PR #8): created and updated ids pass the per-object `view` check, destroyed ids pass a check against the tuples as of deletion, and the `acl_epoch` reset stays for newly shared and revoked objects, which a filtered delta cannot express.
