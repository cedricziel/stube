# Design

## Context

Today `stube-sdk` has `Module { fn manifest() }`, a two-field `Manifest` and a `Registry` that rejects duplicate ids; `stube` serves `/healthz` and `/.well-known/stube` and reads only `STUBE_LISTEN`. There is no database. The shared contract and the binding reconciliation decisions (R1 to R58, which supersede the contract where they differ) are fixed; the R-numbers are labels from the planning record, which is not part of this repository, so every R-citation here is a pointer only: each decision is restated in this design or in a capability spec where it applies, and the text in this change is the source of truth (R59 to R71 are defined only here, in the sections that cite them); this change implements their foundation parts and owns the forward-looking module contract (R49 to R58). Requirements live in `specs/`; motivation in proposal.md.

Implementation order (R1): this is change 1 of 8. Groups 1 to 16 need nothing else. Groups 17 to 22 (household modules REST, module purge, object resolution, settings, exports, Dart client) build on later changes and carry `Requires:` lines; the change is archived when every group has landed.

## Goals / Non-Goals

**Goals:**

- A versioned module contract that calendar, contacts, notes, tasks, bookmarks and music fit without changing it (appendix "Module walkthroughs").
- Household isolation enforced by PostgreSQL, verified at every startup, with no state leaking between pooled transactions.
- One error type, one ID family, one config loader, one sealing service used by every later change.

**Non-Goals:**

- Service traits owned by other changes (`Authz`, `Blobs`, `Jobs`, `Events`, `Search`, `Activity`, `Idempotency`, MCP and route types).
- Implementations of the reserved capabilities `notify`, `mail`, `http_outbound`; protocol mount serving (api-gateway); app passwords (identity).
- Import endpoints (the `Importer` contract is defined, no endpoint); per-module database roles; a WASM host.

## Decisions

### D1. Crate boundaries

| crate            | owns                                                                                                                                                                                                                                                                                                                                                                                         | new dependencies                                                                                                                                                                                                                                                                                      |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `stube-sdk` (renamed from `stube-core`) | contract version, `Module`, `Manifest`, `Capability`, `Migration`, `Contributions` (type map) and this change's contribution types, `ModuleCtx`, `TxScope`, `AppPasswordVerifier`, `LinkLookup`, `HouseholdTx`, `Id<K>`, `GlobalId`, `HouseholdId`, `AccountId`, `Principal` and its parts, `TokenVerifier`, `Sealer`, `HouseholdModules`, `Problem`, `IdPath`/`Json`, `ModuleMetrics`, `Registry` (pure validation and ordering) | `uuid` (v7, serde), `serde`, `serde_json`, `http`, `axum` (no default features + `json`), `sqlx` (`postgres`, `uuid`, no runtime), `prometheus-client`, `futures`; `utoipa` with `macros` (R65); noted additions: `thiserror` (derive only), `serde_path_to_error` (JSON Pointer for `validation`), `semver` (contract ranges, R49) |
| `stube-db` (new) | `Db` (pool), migration runner, `core/db` migrations, `HouseholdTx` source, `InstanceTx`, invariant checks, `Households`, `HouseholdModulesStore`, `SettingsStore`, `PgSealer`, `testing` feature                                                                                                                                                                                             | `sqlx` (`runtime-tokio`, `tls-rustls-ring-native-roots`), `sha2`, `hkdf`, `chacha20poly1305`, `rand`, `jsonschema`; `testing` uses `STUBE_TEST_DATABASE_URL`, else `testcontainers`                                                                                                                   |
| `stube`          | config loading, startup/shutdown, readiness gate, `CoreModule`, discovery, telemetry, admin listener, core REST handlers of this change, export job                                                                                                                                                                                                                                          | `figment`, `toml`, `url`, `tower-http` (`catch-panic`, `trace`), `tracing-opentelemetry`, `opentelemetry_sdk`, `opentelemetry-otlp` (`grpc-tonic`), `zip`                                                                                                                                             |

`stube-sdk` re-exports `sqlx` as `stube_sdk::db::sqlx` so modules use the core's version. Modules depend on `stube-sdk` for services and MAY depend on pure helper crates with no service access (R58), such as a future `stube-dav` WebDAV toolkit or iCalendar/vCard parsers; the rule is "no access to core internals". CLAUDE.md's rule is updated accordingly (task 4.5).

**Public SDK.** `stube-sdk` (today's `stube-core`, renamed in task 1.1) is the module SDK: the only workspace crate a module crate may depend on, besides pure helper crates. First-party modules such as Files and Photos follow the same rule, so whatever they need from the core becomes SDK surface that third-party modules get too. Every workspace crate declares `[package.metadata.stube] kind` as `sdk`, `helper`, `core`, `module` or `bin`, and `scripts/check-architecture.py` (run by `make check`) allows only these internal edges: `module` to `sdk` and `helper`; `sdk` to `helper`; `helper` to `helper`; `core` to `core`, `sdk` and `helper`; `bin` to anything. The `core-mint` feature is the one host-only door, and the check fails when a `kind = "module"` crate enables it. The SDK's public API is versioned with the module contract: it denies `missing_docs`, and CI runs `cargo semver-checks` against the last release, so a breaking SDK change needs a contract major bump (D2).

### D2. Module contract (versioned)

```rust
pub const MODULE_CONTRACT_VERSION: semver::Version = /* 1.0.0 */;
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;   // never async_trait (R24)

#[non_exhaustive]
pub struct Manifest {
    pub id: &'static str,                    // [a-z][a-z0-9-]*, ≤ 32, not reserved (R26), not v[0-9]+
    pub version: &'static str,
    pub contract: &'static str,              // semver range, e.g. "^1" (R49)
    pub requires: &'static [&'static str],   // startup/migration ordering only, no calls
    pub capabilities: &'static [Capability], // R50
    pub protocols: &'static [&'static str],  // e.g. ["caldav", "webdav-sync"], published in discovery (R53)
    pub default_enabled: bool,               // per-household default (R51)
    pub secret_keys: &'static [&'static str],// keys of [modules.<id>] that are secret
}
impl Manifest { pub const fn new(id, version) -> Self; pub const fn contract(self, r) -> Self; /* … one const builder per field */ }

#[non_exhaustive]
pub enum Capability { Db, Blobs, Search, Activity, Jobs, Events, Mcp, Authz,
                      HttpOutbound(Hosts), Notify, Mail, Scratch }
pub enum Hosts { Any, Allow(&'static [&'static str]) }

pub struct Migration { pub version: u32, pub name: &'static str, pub sql: &'static str }   // forward-only (R23)

pub trait Module: Send + Sync + 'static {
    fn manifest(&self) -> Manifest;
    fn migrations(&self) -> &'static [Migration] { &[] }
    fn validate_config(&self, section: &serde_json::Value) -> Result<(), ConfigError> { Ok(()) } // before bind
    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> { Ok(()) }
    fn start(&self, _ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> { Box::pin(async { Ok(()) }) }
    fn stop(&self) -> BoxFuture<'_, ()> { Box::pin(async {}) }
}
```

Contract versioning (R49): additive changes (a new `Manifest` field with a default, a new `Capability` variant, a new contribution type, a new `ModuleCtx` accessor) bump the minor version; removals or signature changes bump the major. `Manifest`, `Capability` and every contribution type are `#[non_exhaustive]` with constructors so fields can be added. `Registry::register` refuses a module whose `contract` range does not match `MODULE_CONTRACT_VERSION`, so the error comes before any ordering or enablement work. The WIT package version equals the contract version.

Capabilities (R50): `ModuleCtx` accessors return `Err(CapabilityError::NotDeclared { module, capability })` and log a warning when the capability is undeclared. At startup the registry fails when a declared capability has no provider (today: `notify`, `mail`, `http_outbound` and `scratch` (R66: per-module temporary directory under the data dir, quota-limited, wiped on restart) are reserved names without providers) and warns when a module contributes a type whose `required_capability()` it did not declare.

### D3. Contributions: an open, typed registry (R25)

```rust
pub trait Contribution: Any + Send + Sync {
    const KIND: &'static str;                                   // "object-resolver", "route", "tool", …
    fn key(&self) -> Option<String> { None }                    // Some → duplicates per kind are refused
    fn required_capability(&self) -> Option<Capability> { None } // compared by `Capability::name()`
}
pub struct Contributions { module: &'static str, slots: HashMap<TypeId, Slot /* kind, items: Vec<Box<dyn Any + Send + Sync>> + key */> }
impl Contributions {
    pub fn add<T: Contribution>(&mut self, item: T) -> &mut Self;
    pub fn get<T: Contribution>(&self) -> impl Iterator<Item = &T>;
}
pub trait ContributionValidator: Send + Sync {                  // registered by the crate that owns the kind
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>>;   // once per kind, over every enabled module
}
impl Validators { pub fn register<T: Contribution>(&mut self, v: Box<dyn ContributionValidator>) -> Result<(), DuplicateValidator>; }
// keyed by TypeId: a type without its own validator aborts startup even if it reuses another kind's name
```

Core-foundation reserves no slots for other changes. Owning changes define `RouteSpec`, `ProtocolMount` (api-gateway), `JobKind`, `RecurringJob`, `EventType`, `EventSubscriber` (jobs-and-events), `ToolSpec`, `ResourceSpec`, `PromptSpec` (mcp-host), `AuthzTypeDef` (authorization), `SearchSource` (search-and-activity). This change defines:

| type                                                                        | key         | purpose                                                                                                                                            |
| --------------------------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `WellKnownClaim { name, target }`                                           | `name`      | R54; target must start with `/dav/<module>/`; refused names: `stube`, `openid-configuration`, `security.txt`, `oauth-*`. Serving is api-gateway's. |
| `ObjectResolver` (boxed trait, below)                                       | object type | R52                                                                                                                                                |
| `Exporter` / `Importer` (boxed traits)                                      | module      | R56                                                                                                                                                |
| `SettingsSchema { household: Value, account: Value }`                       | module      | R57                                                                                                                                                |
| `ClientSurface { nav: Option<NavEntry>, routes, open_with, share_targets }` | module      | R57                                                                                                                                                |
| `PurgeHook` (boxed trait)                                                   | module      | R51; optional, default purge below                                                                                                                 |
| `SnapshotSource` (boxed trait, below) | event type prefix | R67 |

Snapshot backfill (R67): a module whose objects other modules derive data from contributes a `SnapshotSource` for its event type prefix; a subscriber that declares `backfill: true` gets the current objects as snapshot records before live events. Core-foundation defines the source and the declaration; jobs-and-events delivers.

```rust
pub trait SnapshotSource: Send + Sync {
    fn event_type_prefix(&self) -> &'static str;                 // "dev.stube.contacts.contact"
    fn page<'a>(&'a self, ctx: &'a ModuleCtx, tx: &'a mut HouseholdTx, after: Option<&'a str>, limit: u32)
        -> BoxFuture<'a, Result<SnapshotPage, Problem>>;          // stable order, opaque `after`
}
pub struct SnapshotPage { pub records: Vec<SnapshotRecord>, pub next: Option<String> }
#[non_exhaustive]
pub struct SnapshotRecord { pub subject: GlobalId, pub data: serde_json::Value, pub time: OffsetDateTime }
// emitted as CloudEvents with type "<prefix>.snapshot", e.g. "dev.stube.contacts.contact.snapshot"

/// Declaration carried by jobs-and-events' `EventSubscriber` (`EventSubscriber::new(..).backfill(true)`).
pub struct BackfillDecl { pub subscriber: &'static str, pub event_type_prefix: &'static str }
```

A validator owned here refuses a `backfill: true` declaration whose prefix has no `SnapshotSource` among enabled modules, and a second source for the same prefix.

A contribution kind with no registered validator aborts startup ("no compiled-in component handles kind X"), so a module built for a capability the server lacks fails closed.

`CoreModule` (R26): the binary assembles a pseudo-module with id `core` from the core crates' contributions (`stube-identity`, `stube-authz`, `stube-jobs`, …). It has a `ModuleCtx` and `Contributions`, passes the same validators, and is first in startup order. Reserved ids: `core`, `identity`, `authz`, `jobs`, `events`, `blobs`, `search`, `mcp`, `admin`, `api`; problem namespaces `urn:stube:problem:{blobs,mcp,search}:` are therefore safe.

### D4. ModuleCtx, TxScope, Principal

```rust
#[derive(Clone)]
pub struct ModuleCtx(Arc<Inner>);
struct Inner { module: &'static str, declared: Vec<&'static str /* capability names */>, config: serde_json::Value,
               metrics: ModuleMetrics, services: BTreeMap<&'static str /* capability name */, Box<dyn Any> /* Arc<dyn T> */> }  // `db` holds the Arc<dyn TxSource>

impl ModuleCtx {
    pub fn module_id(&self) -> &'static str;
    pub fn config<T: DeserializeOwned>(&self) -> Result<T, ModuleConfigError>;   // [modules.<id>] minus `enabled`
    pub fn begin(&self, scope: &TxScope) -> BoxFuture<'_, Result<HouseholdTx, Problem>>;   // needs `db`
    pub fn metrics(&self) -> &ModuleMetrics;
    pub fn household_modules(&self) -> &dyn HouseholdModules;   // added with the trait (16.1)
    pub fn sealer(&self) -> &dyn Sealer;                        // added with the trait (10.1)
    pub fn service<T: ?Sized>(&self, c: Capability) -> Result<&T, CapabilityError>;   // generic accessor the typed ones wrap
    // later changes add: authz(), blobs(), jobs(), events(), search(), activity(), … → Result<&dyn T, CapabilityError>
}

/// Host-minted. Constructors are `#[doc(hidden)]` behind the `stube-sdk/core-mint` feature (R21).
pub struct TxScope { household: HouseholdId, actor: Actor /* Principal | Job(JobRef) | Event(EventRef) */ }
impl TxScope {
    pub fn from_principal(p: &Principal) -> Result<Self, Problem>;   // Err(household-required) when p.household_id is None
    pub fn household(&self) -> HouseholdId;
    pub fn actor(&self) -> &Actor;
}
pub struct HouseholdTx { tx: sqlx::Transaction<'static, sqlx::Postgres>, household: HouseholdId, search_path: String }  // no lifetime; commit() checks the binding (D5)
```

`TxScope::from_principal` is public (a `Principal` is itself minted only by the verifier); `TxScope::for_job` and `TxScope::for_event` live behind the `core-mint` feature that only core crates enable. CI checks with `cargo tree -e features` that no module crate enables `core-mint`. In-process Rust modules are trusted first-party code, so this guards against bugs (`ctx.begin(body.household_id)` no longer compiles), not malice; the hard boundary for untrusted modules is the WIT host interface (D18).

Principal (R20, final shape; no other change edits it):

```rust
pub type AccountId = Id<Account>;                   // stube:core:account
pub struct ClientId(String);                        // e.g. "stube-files-app", "app-password:<uuid>"
pub struct Scopes(BTreeSet<String>);                // has("files:read"), is_instance_admin() = has("instance:admin")
pub struct Jti(String);
pub type SessionId = Id<Session>;                   // stube:core:session
pub enum Role { Owner, Admin, Member, Guest }
pub enum PrincipalKind { User, Service, Agent, Link }
#[non_exhaustive]
pub struct Principal {
    pub account_id: Option<AccountId>,              // None only for Link
    pub household_id: Option<HouseholdId>,          // None only for instance-admin tokens
    pub membership_role: Option<Role>,
    pub client_id: Option<ClientId>,
    pub scopes: Scopes,
    pub kind: PrincipalKind,
    pub link_id: Option<GlobalId>,                  // stube:core:link:<uuidv7>
    pub token_id: Jti,
    pub session_id: Option<SessionId>,
    pub auth_time: Option<OffsetDateTime>,          // R62; step-up checks (`step-up-required`)
}
pub trait TokenVerifier: Send + Sync {              // implemented by stube-identity (R2)
    fn verify(&self, bearer: &str) -> BoxFuture<'_, Result<Principal, Problem>>;
}
pub trait AppPasswordVerifier: Send + Sync {        // R60; identity implements; api-gateway's protocol-route auth calls it
    fn verify<'a>(&'a self, username: &'a str, password: &'a str) -> BoxFuture<'a, Result<Principal, Problem>>;
}
pub struct LinkState { pub household_id: HouseholdId, pub revoked: bool,
                       pub expires_at: Option<OffsetDateTime>, pub scopes: Scopes }
pub trait LinkLookup: Send + Sync {                 // R61; authorization implements; identity's link-token verifier calls it
    fn lookup<'a>(&'a self, link_id: &'a GlobalId) -> BoxFuture<'a, Result<Option<LinkState>, Problem>>;
}
```

`Principal` is `#[non_exhaustive]` with private fields: modules read them through getters but can neither build a principal nor change one (a cloned principal cannot be moved into another household); `with_*` setters sit behind `core-mint`; `Principal::mint(…)` sits behind the same `core-mint` feature for identity's verifier and test fakes. The instance-admin marker is the `instance:admin` scope (R34), not a separate flag. Services added by later changes follow one pattern: trait in `stube-sdk`, typed accessor reading `services` and checking `declared`, implementation registered with `ModuleCtxBuilder::service::<dyn T>(arc)`.

### D5. Database, RLS and transactions

One login role from `database.url`; it owns every schema. Startup refuses the role when (R22):

```sql
SELECT r.rolname FROM pg_roles r
 WHERE (r.rolsuper OR r.rolbypassrls) AND pg_has_role(current_user, r.oid, 'MEMBER');   -- includes itself
SELECT has_database_privilege(current_user, current_database(), 'TEMP');                  -- must be false
```

The error prints the fix (`CREATE ROLE stube LOGIN …; GRANT CREATE ON DATABASE stube TO stube; REVOKE TEMP ON DATABASE stube FROM PUBLIC;`; the role needs `CREATE` on the database (or must own it) so the bootstrap can create the `core` schema and the module schemas).

Bootstrap (runner, idempotent, not a migration):

```sql
CREATE SCHEMA IF NOT EXISTS core;
CREATE TABLE IF NOT EXISTS core.schema_migrations (
  source text NOT NULL,          -- 'core/<crate>' or 'm_<module>'
  version integer NOT NULL, name text NOT NULL,
  checksum bytea NOT NULL,       -- sha-256 of the embedded SQL bytes
  applied_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (source, version));
```

`core/db` migration 1 (`0001_tenancy.sql`), the only place policies are written (R22):

```sql
CREATE FUNCTION core.current_household() RETURNS uuid LANGUAGE sql STABLE
  AS $$ SELECT nullif(current_setting('stube.household_id', true), '')::uuid $$;
CREATE FUNCTION core.in_instance_scope() RETURNS boolean LANGUAGE sql STABLE
  AS $$ SELECT coalesce(current_setting('stube.scope', true), '') = 'instance' $$;

CREATE FUNCTION core.enable_tenant_isolation(tbl regclass) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
  EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', tbl);
  EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', tbl);
  EXECUTE format('CREATE POLICY stube_tenant_isolation ON %s USING (household_id = core.current_household())
                  WITH CHECK (household_id = core.current_household())', tbl);
END $$;

-- cmds ⊆ {SELECT, INSERT, UPDATE, DELETE}; one policy per command, named stube_instance_<cmd>.
CREATE FUNCTION core.enable_instance_scope(tbl regclass, cmds text[]) RETURNS void LANGUAGE plpgsql AS $$ … $$;
-- For core.households only: a household sees its own row read-only.
CREATE FUNCTION core.enable_household_self(tbl regclass) RETURNS void LANGUAGE plpgsql AS $$ … $$;

CREATE TABLE core.households (
  id uuid PRIMARY KEY,                                     -- UUIDv7, generated in Rust
  name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 200),
  created_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz);                                 -- soft delete (R13); identity hard-deletes later (R40)
SELECT core.enable_instance_scope('core.households', ARRAY['SELECT','INSERT','UPDATE','DELETE']);
SELECT core.enable_household_self('core.households');
```

`nullif(..., '')` matters: after `SET LOCAL` ends, the GUC reads `''`, not NULL, on that pooled connection. A module table:

```sql
CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL, …, PRIMARY KEY (household_id, id));
SELECT core.enable_tenant_isolation('items');
```

Transactions (R21):

- `household_tx(module, &TxScope)`: `BEGIN; SELECT set_config('stube.household_id', $1, true), set_config('stube.scope', '', true), set_config('search_path', 'm_<module>, public, pg_temp', true);`
- `instance_tx() -> InstanceTx`: same with `stube.household_id = ''`, `stube.scope = 'instance'`, `search_path = core, public, pg_temp`. Lives in `stube-db`; never reachable from `ModuleCtx`. It sees only rows admitted by `stube_instance_*` policies (households, identity's accounts and memberships, `core.jobs`/`core.job_schedules`, expiry sweepers). No connection bypasses RLS (R4).
- Binding check: `HouseholdTx` and `InstanceTx` read `stube.household_id`, `stube.scope` and `search_path` back before `commit` (and WASM guests after every statement, below); any value other than the one the transaction set rolls it back with `internal`. Statements of native code that leave a setting changed therefore never commit. The check sees only final values, so native code that switches a setting and restores it before commit is not caught: native modules are first-party, trusted code (MVP brief), and the guarantee against deliberate switching comes from the WASM host's per-statement checks (D18) for untrusted guests.
- Pool: `after_release` runs `DISCARD TEMP; RESET ALL`; connect options set `idle_in_transaction_session_timeout = 60s` and `statement_timeout = 30s` (jobs raise it per transaction with `SET LOCAL`). Both settings and `pg_temp` last on the path close review finding 1; revoking `TEMP` makes temp tables impossible anyway.
- Writes that must commit with household data (authz tuples, outbox events, activity, blob references) take `&mut HouseholdTx`.

Startup invariant check (R22), one error listing every violation:

1. For every relation in a non-system schema (`nspname NOT IN ('pg_catalog','information_schema') AND nspname NOT LIKE 'pg_%'`): schema is `core` or `m\_%`, else violation; `relkind` `m` (materialized view) or `f` (foreign table) is a violation anywhere. Extensions' objects (`pg_depend` deptype `e`, e.g. pgvector's types) are excluded.
2. Every table (`r`, `p`) in `core` (except `core.schema_migrations`) and `m_*` has `relrowsecurity` and `relforcerowsecurity`.
3. Its permissive policies (`pg_policies.permissive = 'PERMISSIVE'`) are exactly helper-created ones: names in {`stube_tenant_isolation`, `stube_instance_select|insert|update|delete`, `stube_household_self`}, and each `qual`/`with_check` text equals the expression the helper produces (compared against a reference table created by the helpers in a scratch schema at startup, so PostgreSQL's deparsing is the same on both sides). Restrictive policies are allowed.
4. Every `m_*` table has `household_id uuid NOT NULL` and `stube_tenant_isolation`. A `core` table with a nullable `household_id` is allowed only for `core.jobs` and `core.job_schedules` (R17).
5. The `core.*` RLS helper functions (`current_household`, `in_instance_scope`, `enable_tenant_isolation`, `enable_instance_scope`, `enable_household_self`) exist exactly once each, are not `SECURITY DEFINER`, and a SHA-256 over their catalog fields (language, source, argument and result types, security, volatility, parallel safety, settings; stable across PostgreSQL versions, unlike `pg_get_functiondef`) equals the value recorded in `core.helper_digests` when `core/db` migration 1 created them (R71); a replaced or overloaded helper is a violation.

`core.accounts` and `core.memberships` are owned by `identity` (R7); memberships uses `core.enable_instance_scope` only.

### D6. Migrations

- Sources are `(tracking key, schema, &'static [Migration])`: `core/<crate>` keys for core crates (tables in `core`), `m_<module>` for modules (hyphen → underscore). Versions 1..n contiguous, checked before touching the database.
- Runner holds `pg_advisory_lock(0x5354_5542_45)` on a dedicated connection, bootstraps, then per source in startup order: create schema; compare recorded rows (checksum mismatch → error; recorded version not embedded → error); apply each pending migration in its own transaction with `SET LOCAL search_path = <schema>, public` and record it in the same transaction.
- Schema-only (R23, R71): before applying, a lexer (aware of comments, quoted identifiers, string literals and dollar quotes) rejects: any top-level statement starting with `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `COPY`, `TRUNCATE`, `DO`, `EXPLAIN`, `SET`, `RESET`, `EXECUTE`, `PREPARE` or a transaction-control keyword (`BEGIN`, `START`, `COMMIT`, `END`, `ROLLBACK`, `ABORT`, `SAVEPOINT`, `RELEASE`); `U&` escaped identifiers and strings; `pg_settings` (an `UPDATE` of it is a `SET`); inside function and procedure bodies, nested function or procedure definitions and `ALTER ROLE|USER|DATABASE`; any `INSERT`, `UPDATE`, `DELETE` or `MERGE` inside a `WITH` clause (a statement starting with `WITH` is not exempt from the DML check, so `WITH removed AS (DELETE FROM core.schema_migrations RETURNING source) SELECT count(*) FROM removed` is refused; the same keywords stay allowed inside function and procedure bodies); dollar-quoted bodies outside `CREATE [OR REPLACE] FUNCTION|PROCEDURE` (DML inside a function or procedure body is allowed, e.g. triggers); any schema-qualified name other than the migration's own schema, except calls of the `core.*` helpers (`core.enable_tenant_isolation`, `core.enable_instance_scope`, `core.current_household`, `core.in_instance_scope`) and the `pg_catalog` schema; `ALTER TABLE … {ENABLE|DISABLE|FORCE|NO FORCE} ROW LEVEL SECURITY` and `CREATE|ALTER|DROP POLICY`. Policies exist only through the helpers, whose bodies run inside `core/db`'s own functions. `core/db` migration 1 is the one source allowed to define the helpers (the lexer exempts that migration by checksum). `core/db` migration 10 is exempt the same way, by source, version and exact text, and holds one `SECURITY DEFINER` function, `core.record_backup_outcome`, with its `REVOKE` and grant: the backup login stays read-only and still records how a backup went. Because `core.current_household()` reads the transaction setting `stube.household_id`, any code that can call `set_config` could move a transaction into another household after the host bound it. The lexer therefore also rejects, everywhere including function and procedure bodies: `set_config`; `SET`/`RESET` statements; a `SET` clause in `CREATE|ALTER FUNCTION|PROCEDURE`; `ALTER ROLE|DATABASE … SET`; `SECURITY DEFINER`; PL/pgSQL `EXECUTE`; the built-ins that run a query given as text (`query_to_xml`, `query_to_xmlschema`, `query_to_xml_and_xmlschema`, `cursor_to_xml`, `cursor_to_xmlschema`, `dblink*`); and `LANGUAGE` other than `sql` or `plpgsql`. With these gone, migration-created code has no path, direct or indirect, to a setting. Data backfills are per-household jobs on `HouseholdTx`. Reference data needed at startup is written by code after migrations, in `InstanceTx`.
- Forward-only: no down migrations and no round-trip tests anywhere (R23). Rollback = restore the pre-upgrade backup and start the previous binary; destructive changes use expand/contract across two releases.

### D7. Global IDs

```rust
pub trait IdKind { const MODULE: &'static str; const TYPE: &'static str; }
pub struct Id<K: IdKind>(Uuid, PhantomData<K>);   // Copy, Eq, Ord, Hash
impl<K: IdKind> Id<K> { pub fn new() -> Self; pub fn from_uuid(u: Uuid) -> Result<Self, IdError>; pub fn uuid(&self) -> Uuid; }
// Display/FromStr/Serialize/Deserialize: string form. sqlx Encode/Decode/Type: bare uuid.
pub struct GlobalId { module: Box<str>, ty: Box<str>, uuid: Uuid }   // untyped, for authz tuples/events
pub struct Household; impl IdKind for Household { const MODULE: &str = "core"; const TYPE: &str = "household"; }
pub type HouseholdId = Id<Household>;
#[macro_export] macro_rules! id_kind { ($name:ident, $module:literal, $ty:literal) => { … } }
```

`Id::new()` uses `uuid::Uuid::now_v7()` behind a process-wide `ContextV7` so IDs within one millisecond stay ordered. `AccountId` is declared here (needed by `Principal`); `GroupId` and module IDs are declared by their owning changes with `id_kind!`. `IdPath<K>` extractor maps any parse failure to `not-found`; `stube_sdk::http::Json<T>` maps deserialization errors to `validation` with an RFC 6901 pointer from `serde_path_to_error`.


### D8. Problem

```rust
pub struct Problem {
    type_: Cow<'static, str>,          // full URN
    title: Cow<'static, str>,
    status: StatusCode,
    detail: Option<String>,
    extensions: serde_json::Map<String, Value>,   // flattened on output
    headers: HeaderMap,                // Allow, Retry-After
}
pub enum CoreProblem { Validation, Unauthenticated, StepUpRequired, HouseholdRequired, Forbidden, NotFound,
    MethodNotAllowed, Conflict, CannotCalculateChanges, PreconditionFailed, PayloadTooLarge,
    IdempotencyKeyReused, RateLimited, Internal, NotReady, InsufficientStorage }
impl Problem {
    pub fn core(p: CoreProblem) -> Self;
    pub fn module(module: &'static str, slug: &'static str, status: StatusCode, title: &'static str) -> Self;
    pub fn standard(type_uri: &'static str, status: StatusCode, title: &'static str) -> Self; // IETF/IANA-registered types, verbatim
    pub fn validation(errors: impl IntoIterator<Item = FieldError>) -> Self;
    pub fn internal(err: &(dyn Error + 'static)) -> Self;   // logs err at ERROR with the current trace id
    pub fn with_detail(self, d: impl Into<String>) -> Self;
    pub fn with_extension(self, k: &str, v: impl Serialize) -> Self;
}
impl IntoResponse for Problem;   // application/problem+json
```

Problem types (complete core registry, R11; other changes add only `urn:stube:problem:<module>:<slug>` types or standard-registered types):

| slug | status |
| --- | --- |
| `validation` | 400 |
| `unauthenticated` | 401 |
| `step-up-required` | 401 |
| `household-required` | 403 |
| `forbidden` | 403 |
| `not-found` | 404 |
| `method-not-allowed` | 405 |
| `conflict` | 409 |
| `cannot-calculate-changes` | 410 |
| `precondition-failed` | 412 |
| `payload-too-large` | 413 |
| `idempotency-key-reused` | 422 |
| `rate-limited` | 429 |
| `internal` | 500 |
| `not-ready` | 503 |
| `insufficient-storage` | 507 |

 `household-required` is 403: the caller is authenticated but its token is not bound to a household. The router sets `fallback` and `method_not_allowed_fallback` to problem responses and wraps everything in `CatchPanicLayer` producing `internal`. A response middleware adds `trace_id` to every `internal` problem. The panic handler and the `internal` error path log the message only after `Redactor::scrub`: the `Redactor` is built after configuration loads from every registered secret value (core and module `secret_keys`, after `_FILE` resolution) and replaces each occurrence with `[redacted]`, and it also replaces the userinfo of any `scheme://user:pass@` URL, so a credential the configuration does not know is still removed. The log entry keeps `trace_id`, the panic location and the scrubbed message.



### D9. Configuration

```toml
[server]                                     # owned by stube
listen = "127.0.0.1:8080"                    # STUBE_LISTEN kept as alias
public_url = "https://home.example.org"      # default http://<listen> on loopback only
data_dir = "/var/lib/stube"                  # default ./data
master_key_file = "/var/lib/stube/master.key" # default <data_dir>/master.key (R27)
trusted_proxies = []                         # CIDRs; consumed by api-gateway and identity
shutdown_timeout = "30s"
# [server.cors], [server.rate_limit]         registered by api-gateway
[database]                                   # owned by stube-db
url = "postgres://stube@db/stube"            # secret, required
max_connections = 10
connect_timeout = "30s"
[observability]                              # owned by stube
log_filter = "info"                          # RUST_LOG overrides
log_format = "text"                          # text | json
otlp_endpoint = "http://collector:4317"      # unset = no export; OTEL_EXPORTER_OTLP_ENDPOINT also honored
service_name = "stube"
admin_enabled = true
admin_listen = "127.0.0.1:9464"
# [identity] [authz] [blobs] [jobs] [search] [mcp]   registered by their crates (R45)
[modules.files]
enabled = true
```

- `ConfigSections` registry: `register::<T: DeserializeOwned + Default>(path, secret_keys)`; paths may be subsections (`server.cors`). Unknown sections and keys are detected once, after every crate registered and every module's `validate_config` ran, all before any listener binds.
- Loader: figment, `Serialized::defaults` ← `Toml::file` ← `Env::prefixed("STUBE_").split("__")` with `_`→`-` in the module-id segment; `STUBE_CONFIG` and `*_FILE` are filtered out and `_FILE` is resolved in a pre-pass for every registered secret key, core or module (`Manifest.secret_keys`).
- Secrets (review finding 6): `Secret<String>` deserializes from any scalar (string, integer, float, bool) into a string, so figment's integer parsing of `123456` never yields a type error; every validation error on a secret path is rebuilt with the value removed (`ConfigError::Invalid { key, source, reason }` without the actual value). `Debug`/`Display` print `[redacted]`; sqlx connect errors are re-wrapped so the URL is never formatted.

### D10. Sealing (R27)

```rust
pub trait Sealer: Send + Sync {
    fn seal(&self, purpose: &str, context: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError>;
    fn open(&self, purpose: &str, context: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError>;
    fn derive(&self, purpose: &str, context: &[u8]) -> DerivedKey;   // HKDF-SHA256 over every retained key version (R59)
}
pub struct DerivedKey { current: u32, keys: BTreeMap<u32, Zeroizing<[u8; 32]>> }   // one derived key per version in the file
impl DerivedKey {
    pub fn seal(&self, aad: &[u8], plaintext: &[u8]) -> Vec<u8>;                     // current version, written into the envelope
    pub fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError>;    // version read from the envelope
    pub fn mac(&self, data: &[u8]) -> Vec<u8>;                     // u32 BE version ‖ HMAC-SHA256 under the current version
    pub fn verify_mac(&self, data: &[u8], tag: &[u8]) -> bool;     // version read from the tag; constant-time
}
```

Users of `derive` with distinct purposes: api-gateway (`stube/idempotency/v1` for sealed replays, `stube/cursor/v1` for sealed cursors), mcp-host (`mcp/confirmation-state/v1`; `mac` under `mcp.audit` for keyed hashes of audited tool arguments). `DerivedKey` uses the same sealed format as `Sealer::seal`, whose header carries the master key version. Rotation therefore covers derived keys too: `derive` computes `HKDF-SHA256(master[v], label(purpose, context))` (below) for every version `v` still in the key file, `seal` and `mac` use the highest, and `open` and `verify_mac` pick the key for the version recorded in the envelope or tag. A version that left the file fails with `SealError::RetiredKey(v)` (`verify_mac` returns `false`), the same as `Sealer::open`. Callers keep calling `derive(…).open(…)`; nothing outside the sealer stores a version.

```rust
```

- Key file: lines `<version>:<base64 32 bytes>`; highest version seals, all versions open. Mode must be `0600` (or stricter) and owned by the process user.
- Sealed format: `0x01 | key_version u32 | nonce[24] | XChaCha20-Poly1305(ciphertext||tag)`. `label(purpose, context) = len(purpose) u32 BE || purpose || context` (length-prefixed, so no purpose and context pair aliases another). `Sealer::seal` encrypts under `HKDF-SHA256(master[v], "stube/master-seal")` with AAD `label(purpose, context)`; derived keys are `HKDF-SHA256(master[v], label(purpose, context))`. The raw master key only feeds HKDF and the key check. Key versions are 1 to 2147483647 (the `integer` column).
- `core.sealing_keys (version integer PRIMARY KEY, key_check bytea NOT NULL, created_at timestamptz)`, instance scope (`SELECT`, `INSERT`). `key_check` = HMAC-SHA256(key, "stube key check"). First start with no row and no file: generate key version 1, write the file, insert the row. Row present and file missing, or a file key whose check mismatches its row: refuse to start. Every version in the file is compared with its own row; versions with a row but absent from the file are retired and do not fail startup as long as the file holds the highest recorded version. New versions in the file get a row on first start.
- Sealing does not replace backups: the docs say to back up the key file separately from the database.

### D11. Startup, readiness, shutdown

1. Parse CLI and config sections; init telemetry. Errors → exit 2 before binding.
2. `Registry::resolve`: ids, contract ranges, capabilities, `requires`, instance-disabled modules → ordered modules (core first). Run every enabled module's `validate_config`, then the unknown-key check.
3. Collect contributions (`CoreModule` + modules) and run every validator.
4. Lazy pool (no I/O); build `ModuleCtx`s; build routers: core routes of this change on the public router; module and core-crate routes are mounted by api-gateway once it lands (R28); admin router `/metrics`, `/healthz`, `/readyz`.
5. Bind both listeners behind the readiness gate (`Starting / Ready / Stopping`); in Starting, routes other than `/healthz` and `/readyz` get `not-ready` with `Retry-After: 5`.
6. Wait for the database (backoff up to `database.connect_timeout`), role and `TEMP` checks, migrate, invariant check, master key check, start modules in order. Any failure: stop started modules in reverse, exit 1.
7. Ready. On SIGTERM/SIGINT: Stopping, graceful shutdown bounded by `server.shutdown_timeout`, stop modules in reverse, close pool, flush the tracer provider.

`/readyz` on failure: `not-ready` problem with `checks: { database: ok|failing, migrations: pending|applied, modules: starting|started }`; DB probe `SELECT 1`, 2 s timeout, cached for 1 s.

### D12. Discovery

```json
{
  "name": "stube",
  "version": "0.1.0",
  "public_url": "https://home.example.org",
  "modules": [
    {
      "id": "calendar",
      "version": "0.1.0",
      "api": "/api/calendar/v1",
      "protocols": ["caldav", "webdav-sync"]
    }
  ],
  "links": {}
}
```

- `links`: `BTreeMap<String, Url>`; core components may also add top-level capability objects (`mcp`, `search`, `events`, R41). Identity adds `oauth-authorization-server` and `openid-configuration` links; jobs-and-events adds `events`.
- Anonymous discovery lists instance-enabled modules and is identical for every caller (`Cache-Control: public, max-age=300`). Per-household enablement and client surfaces are in the authenticated `GET /api/v1/household/modules` (D14), which is the "authenticated discovery" of R51/R57.
- Dart `ServerInfo` gains `publicUrl`, `links`, `ModuleInfo { version, apiBase, protocols }`; `apiBase` defaults to `/api/<id>/v1`.

### D13. Observability

- `tracing-subscriber` registry: `EnvFilter` (`RUST_LOG` else `observability.log_filter`), fmt layer (text or JSON with `trace_id` field), `tracing-opentelemetry` layer. The SDK tracer provider is always installed (so trace IDs exist and appear in logs and `internal` problems); a batch OTLP exporter is attached only when an endpoint is configured.
- `TraceContextPropagator` extracts `traceparent`/`tracestate`. `TraceLayer` spans record `http.request.method`, `http.route` (`MatchedPath` or `unmatched`) and `http.response.status_code`; header and URI recording is restricted to the path, so query strings and `Authorization`/`Cookie`/`Set-Cookie` are never recorded.
- Metrics: one `prometheus_client::Registry`. Core: `stube_build_info{version}`, `stube_http_server_request_duration_seconds{method,route,status}` (histogram; its `_count` is the request count), `stube_db_pool_connections{state}`. `ModuleMetrics` registers each module metric on the shared registry as `stube_<module>_<name>` (hyphens in the id become underscores).



### D14. Household modules (R51) and client surfaces (R57)

```sql
CREATE TABLE core.household_modules (
  household_id uuid NOT NULL, module_id text NOT NULL, enabled boolean NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(), updated_by uuid,
  PRIMARY KEY (household_id, module_id));
SELECT core.enable_tenant_isolation('core.household_modules');
SELECT core.enable_instance_scope('core.household_modules', ARRAY['SELECT']);   -- job/event skip checks

pub trait HouseholdModules: Send + Sync {
    fn is_enabled<'a>(&'a self, household: HouseholdId, module: &'a str) -> BoxFuture<'a, Result<bool, Problem>>;
    fn enabled_set(&self, household: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>>;
}
```

- Effective value: instance-disabled → off; row present → `enabled`; else `Manifest.default_enabled`. Cached per household for 5 s, invalidated in-process when the writing transaction commits (`HouseholdModulesStore::commit`; a generation counter keeps reads that overlapped the write from caching the old value), so a disable is seen by other processes within 5 s (the bound the household-modules spec states); enforcement points (api-gateway routes and protocol mounts, mcp-host listing, jobs-and-events skip, search-and-activity filtering) call this trait.
- Module writes and the purge (D17): the cached value above only admits a request. A household transaction of a module opened for a request (not a job, for which the purge waits while its row is `running`, nor an event, whose delivery holds the module's lock) asks `core.module_write_gate` in the query every commit already sends, so it costs no round trip. A transaction that wrote nothing passes and takes no lock. One that wrote reads the household's stored choice first: a row that says off refuses at once, without waiting, so a writer whose module is already off never queues behind a purge that may need its rows. Otherwise it takes the shared side of the (household, module) lock and reads the choice again, so it either commits before the purge gets the exclusive lock, or is refused. A try-lock also fails while an exclusive request only waits, so a miss waits for at most 2.5 s (`lock_timeout`) and then answers `not-ready`; while a change of the choice waits behind a long shared holder, such as a backfill, writes of that module therefore answer `503`. An enqueue can still queue behind a purge: when the module goes off between its first check and its lock, PostgreSQL aborts one side and the purge job retries. An MCP tool call runs in the scope of its principal, so it is checked like a REST write. Refused as off is the gateway's `not-found`, which the gateway does not store under the `Idempotency-Key`. The gate needs READ COMMITTED, so household transactions set it and the gate refuses any other level. A household without a stored row passes: a module that is off by default was never served to it. The core routes that write a module's rows (settings patches, creating a share or a share link, revoking a link) guard the same way; removing a share does not, because it brings nothing back and access must stay removable. Not covered: what a request wrote outside PostgreSQL (the data directory, an external mount) before its commit was refused, and uploads through the core blob API, whose transactions are the core's, until a module references them.
- `GET /api/v1/household/modules` (any household member, `core:read`; `Link` principals refused by scope): items `{id, name?, version, enabled, protocols, surface?}`, where `name` is the navigation entry's label. Principals with `core/household#manage` also see disabled modules (with `enabled: false` and no surface, so `name` is what names them); others see enabled modules only. MCP `core_list_modules` (read-only, `readOnlyHint`) returns the same items.
- `PUT /api/v1/household/modules/{id}` `{enabled}`: `core/household#manage`, `Idempotency-Key`, `RouteMeta.idempotency = Replay`. When the effective value changes it emits `dev.stube.core.module.enabled` or `.disabled` in the same transaction (R64). REST only: toggling features is household administration done in the apps; exposing it to agents adds a destructive path that confirmation cannot protect against a malicious client (R43).
- `DELETE /api/v1/household/modules/{id}/data`: `core/household#own` and the household administration scope `core:admin`, so an app granted only `core:write` cannot delete data; 409 `conflict` unless the household's own choice is off (the stored choice, else the manifest default; the instance setting is ignored, because a module off only on the instance comes back with its data when the operator enables it); enqueues job `core.module-purge` (dedup key household+module) and answers `202 {job}`. The job first stops the module's jobs: in a transaction of its own, under the module lock and only while the household's choice is off, `stube_jobs::module_purge::remove_module_jobs` deletes the module's jobs and schedules of the household and asks running ones to stop (jobs-and-events D9). While one still runs, the job returns `Retry` after 5 s and logs the module and the job kinds at warn. The job is never dead-lettered (R69), because waiting spends attempts; a job that ignores cancellation, or a purge that keeps failing, leaves it pending and the module off. It then opens a second `TxScope::for_job` household transaction for the module, looks for running jobs again under the lock, rolling back to retry if there is one, and runs the module's `PurgeHook`, or the default purge (delete from every `m_<module>` table in reverse foreign-key order), and in both cases deletes the household's `core.settings` rows for the module, household and account scoped, in the same transaction; then it emits `dev.stube.core.module.purged` (`subject` = household global ID, `data.module`) in the same transaction. Overlap with enabling: `DELETE …/data`, `PUT … {enabled: true}` and the purge job each start with `HouseholdModulesStore::lock`, a transaction-scoped advisory lock on (household, module) that works whether or not a row exists and stores no choice the household did not make, so they serialize. `DELETE` checks the household's choice and enqueues the job inside that lock. `PUT` that would turn the module on answers 409 `conflict` while a `core.module-purge` job for the household and module is `scheduled`, `pending` or `running` (looked up by its dedup key). The job re-reads the household's choice under the lock before deleting; if it is on, it returns `Done` without deleting or emitting `purged`, and logs the skip. The choice changes only through `PUT`, serialized by the lock and refused while the job is live, so no instance configuration can put the module on for the household while the delete runs, and nothing written while it was on is deleted. Subscribers (authz tuples of the module's types, search, activity, blob references) purge their own module-specific rows. A purge starts only from this endpoint: the job-administration retry endpoints (household and instance) answer 409 `conflict` for `core.module-purge`, because they need no ownership and could run it again after the module was used again. A module the instance disables is not started, so its `PurgeHook` cannot run; when it has one, `DELETE` answers 409 `conflict` and the job fails without deleting, rather than running the default purge in the hook's place. REST only, same reason as `PUT`. While a purge is queued or running, `DELETE` answers with its job and `PUT {enabled: false}` with the unchanged state, both without the lock, which the purge holds for as long as it deletes. Known limit: purge hooks do not run in `stube worker` (no shipped module has one).
- `ClientSurface`: `NavEntry { name, icon }` (icon from the shared `stube_ui` icon set), `routes: Vec<RoutePattern>` (e.g. `/calendar/event/{id}`), `open_with: Vec<{mime, route}>`, `share_targets: Vec<{mime, route}>`. Validated at startup (patterns parse, MIME types syntactically valid).

### D15. Object resolution (R52)

```rust
pub trait ObjectResolver: Send + Sync {
    fn object_type(&self) -> &'static str;                         // "contacts/contact"
    fn resolve<'a>(&'a self, ctx: &'a ModuleCtx, scope: &'a TxScope, ids: &'a [GlobalId])
        -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>>;     // ids already authz-filtered
}
#[non_exhaustive]
pub struct ObjectSummary { pub id: GlobalId, pub r#type: String, pub title: String, pub subtitle: Option<String>,
    pub icon: String, pub mime: Option<String>, pub updated_at: OffsetDateTime, pub deep_link: String, pub web_url: Option<Url> }
```

`POST /api/v1/objects/resolve` (≤ 100 IDs, `core:read`): group IDs by type; drop types of modules off for the household; `Authz::check_batch(principal, "view", ids)`; call each resolver with the visible IDs; everything else (unknown type, invisible, missing) goes into `not_found` without distinction. Read-only: no `Idempotency-Key` handling (it is a POST only because of the ID list size). MCP `core_resolve` calls the same service function. Search, activity, notifications and share lists render through this function server-side.

### D16. Settings (R57)

```sql
CREATE TABLE core.settings (
  household_id uuid NOT NULL, module_id text NOT NULL,
  account_id uuid,                                 -- NULL = household settings
  value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now(), updated_by uuid);
CREATE UNIQUE INDEX settings_key ON core.settings (household_id, module_id, account_id) NULLS NOT DISTINCT;
SELECT core.enable_tenant_isolation('core.settings');
```

Account settings are per (household, account): accounts are instance-wide, but row-level security keys on the household, and preferences such as a default calendar differ per household. Schemas are compiled with `jsonschema` at startup (defaults validated). `GET /api/v1/settings/{module}` (`core:read`), `PATCH …/household` (`core/household#manage`, `core:write`), `PATCH …/account` (any `User`/`Agent` principal, own account only); JSON Merge Patch (RFC 7396), validated, errors as `validation` with pointers; `Idempotency-Key` via the gateway. `ctx.settings(&scope)` gives modules typed reads. MCP `core_get_settings` and `core_update_settings` share the service functions; an assistant also needs the module's own read or write scope, and the person confirms every change, because one call can switch on something for the whole household, such as face recognition. The module id `core` holds core-level settings.

### D17. Portability (R56)

```rust
pub trait Exporter: Send + Sync {
    fn formats(&self) -> &'static [ExportFormat];             // e.g. { name: "icalendar", standard: "RFC 5545", ext: "ics" }
    fn export<'a>(&'a self, ctx: &'a ModuleCtx, scope: &'a TxScope, target: ExportTarget, out: &'a mut dyn ExportSink)
        -> BoxFuture<'a, Result<(), Problem>>;
}
pub enum ExportTarget { Household, Account(AccountId) }
pub trait ExportSink: Send { fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>>; }
pub trait Importer: Send + Sync { /* formats(); import(ctx, scope, reader) — no endpoint in this change */ }
```

A module that declares `Capability::Records` and contributes no exporter is exported by the core: the collections that the account owns in an account export, and a fixed note in a household export. An exporter replaces that.

```sql
CREATE TABLE core.exports (
  household_id uuid NOT NULL, id uuid NOT NULL, account_id uuid NOT NULL,
  scope text NOT NULL CHECK (scope IN ('household','account')),
  status text NOT NULL CHECK (status IN ('pending','running','complete','failed')),
  blob_hash text, error jsonb, created_at timestamptz NOT NULL DEFAULT now(),
  completed_at timestamptz, expires_at timestamptz, PRIMARY KEY (household_id, id));
SELECT core.enable_tenant_isolation('core.exports');
SELECT core.enable_instance_scope('core.exports', ARRAY['SELECT','DELETE']);   -- expiry sweeper
```

- `POST /api/v1/exports` → row + job `core.export` → `202`. Household exports need `core/household#own`; account exports cover objects the account owns (each exporter decides ownership via its own data and `Authz`).
- The job streams a ZIP through `Blobs::put` (blob-storage D12): `manifest.json` (`stube_version`, `created_at`, `scope`, `household`, `modules: [{id, folder, formats, exported, reason?}]`) and `<module>/…`. `modules` lists every compiled-in module, also instance-disabled ones (their contributions are not collected, so the job takes the ids from the `Registry`, not from the exporter list); a module that is not exported carries `reason` `no-exporter` or `instance-disabled`. The export object `stube:core:export:<uuid>` is an authz type contributed by `CoreModule` with `view` for the requester only; download is `GET /api/v1/blobs/{hash}?via=stube:core:export:<id>`.
- `GET /api/v1/exports/{id}`: status and download URL; other accounts get 404. Expiry is checked at request time (status and download answer 404 from `completed_at + 7 days`, before any job runs). A daily recurring job then releases each expired export's blob reference (its `blob_hash`, so blob storage removes the archive once unreferenced) and only then deletes the `core.exports` row.
- No MCP tool: an export makes all household data reachable outside the household (R43); REST only.

### D18. WIT mapping

```wit
package stube:core@1.0.0;            // = MODULE_CONTRACT_VERSION

interface types {
  record manifest { id: string, version: string, contract: string, requires: list<string>,
                    capabilities: list<capability>, protocols: list<string>, default-enabled: bool,
                    secret-keys: list<string> }
  variant capability { db, blobs, search, activity, jobs, events, mcp, authz,
                       http-outbound(option<list<string>>), notify, mail, scratch }
  record migration { version: u32, name: string, sql: string }
  record contribution { kind: string, key: option<string>, payload-json: string }  // open registry (R25)
  record problem { %type: string, title: string, status: u16, detail: option<string>, extensions-json: option<string> }
  resource tx-scope;                 // host-minted, opaque to the guest
}

interface db {                       // host import
  use types.{tx-scope, problem};
  variant value { null, boolean(bool), int(s64), float(f64), text(string), bytes(list<u8>), uuid(string), json(string) }
  resource transaction {
    execute: func(sql: string, params: list<value>) -> result<u64, problem>;
    query: func(sql: string, params: list<value>) -> result<list<list<value>>, problem>;
    commit: func() -> result<_, problem>;
  }
  begin: func(scope: borrow<tx-scope>) -> result<transaction, problem>;
}

interface export {                   // host import: host-owned export sink
  use types.{problem};
  resource file-writer {
    write: func(chunk: list<u8>) -> result<_, problem>;
    finish: func() -> result<_, problem>;      // ExportSink::file writer completes
  }
  resource export-sink {
    file: func(path: string) -> result<file-writer, problem>;   // ExportSink::file
  }
}

interface module {                   // guest export
  use types.{manifest, migration, contribution, problem, tx-scope};
  use export.{export-sink};
  manifest: func() -> manifest;
  migrations: func() -> list<migration>;
  validate-config: func(section-json: string) -> result<_, problem>;
  contribute: func() -> result<list<contribution>, problem>;
  start: func(config-json: string) -> result<_, problem>;
  stop: func();
  resolve: func(scope: borrow<tx-scope>, ids: list<string>) -> result<string, problem>;          // ObjectResolver
  export: func(scope: borrow<tx-scope>, target: string, sink: borrow<export-sink>) -> result<_, problem>;
  purge: func(scope: borrow<tx-scope>) -> result<_, problem>;
}

world stube-module {
  import db;
  import export;
  export module;
  export wasi:http/incoming-handler@0.2.0;   // /api/<id>/v… and /dav/<id>/ routes
}
```

The host makes the boundary hold for untrusted guests (review finding 3): `tx-scope` is a host resource the guest cannot fabricate; `db.execute`/`query` parse each statement with a SQL parser and accept only a single `SELECT`, `INSERT`, `UPDATE` or `DELETE` (R71; everything else, including DDL, `SET`, `RESET`, `CALL`, `COPY`, transaction control and multiple statements, is refused), with no schema-qualified name other than the module's own schema; the connection's role cannot create temp tables. Function calls are allow-listed, not block-listed: a guest statement may call only the module's own functions (which passed the migration lexer, so none of them sets a setting or runs dynamic SQL) and built-ins from a fixed list of pure functions (operators, casts, string, date, JSON and aggregate functions); `set_config`, `current_setting`, the `query_to_xml` family, `dblink*` and every other built-in that runs SQL or touches settings are refused, whether called directly or schema-qualified. As a second line, the host reads `stube.household_id`, `stube.scope`, `search_path` and `role` after each guest statement and before `commit`; any value other than the one the host set rolls the transaction back and returns `internal`. A guest therefore cannot move its transaction out of the household its `tx-scope` was minted for. Contribution payloads are JSON so new contribution kinds need no WIT change. Not directly WIT-expressible: `axum` routes (→ `wasi:http`), `sqlx` (→ `db`), `ModuleMetrics` (→ future `metrics` import), each service accessor (→ one host import per service, added by its change).

### D19. Spec rules, owned schema, events, portability

- Authorization-denied variants: tenancy (cross-household), household-modules, object-resolution, portability and settings include them. Discovery, health, metrics, configuration and sealing expose no user data.
- REST/MCP parity: `core_list_modules`, `core_resolve`, `core_get_settings`, `core_update_settings` have parity scenarios. Module toggling, module purge and exports are deliberately REST-only (D14, D17).
- `Idempotency-Key`: scenarios for `PUT /household/modules/{id}`, `DELETE …/data`, `POST /exports`, settings `PATCH`. `POST /objects/resolve` is read-only.
- OpenAPI: groups 17 to 21 add core endpoints; task 22.1 regenerates the Dart client (api-gateway group 11 tooling).
- Owned: schema `core`; tables `core.schema_migrations`, `core.households`, `core.household_modules`, `core.settings`, `core.exports`, `core.sealing_keys`; the policy helper functions.
- CloudEvents emitted: `dev.stube.core.module.enabled`, `dev.stube.core.module.disabled` (on a changed effective value from `PUT`, in the same transaction; R64) and `dev.stube.core.module.purged`, all household-scoped with `data.module`. Consumed: none. `household.created`/`.deleted` are identity's (R13, R40).
- Portability: household data leaves through the export archive (ZIP, `manifest.json`, standard formats per module). The master key file is the only new file on disk (`<data_dir>/master.key`, text, mode 0600); configuration is TOML.

## Risks / Trade-offs

- Refusing superuser and `TEMP`-privileged roles breaks "point it at the default Postgres container" → the error prints the SQL; the verify skill and test support create a suitable role.
- In-process modules are trusted Rust: `core-mint` and `search_path` stop bugs, not malice → WASM guests get only the filtered `db` interface (D18); per-module roles remain open.
- Comparing policy expressions depends on PostgreSQL's deparser → compare against helper-created reference policies on the same server, never against string literals.
- The migration lexer could reject valid DDL with unusual quoting → it only inspects the first keyword of top-level statements; a false positive names the statement so the author can see it.
- The setting and dynamic-SQL rules of the lexer are a block list over migration code → they name every PostgreSQL path from SQL to a setting (`set_config`, `SET`, function `SET` clauses, `EXECUTE`, the text-query built-ins, other languages); WASM guest statements use an allow list instead and the host re-reads the binding after each statement.
- RLS adds a predicate to every query → tenant indexes lead with `household_id`.
- Losing the master key makes sealed data unrecoverable → startup refuses rather than regenerating; docs require backing up the key file.
- Database tests need `STUBE_TEST_DATABASE_URL` (an admin URL; CI runs a Postgres service) or a Docker daemon → `make check` fails loudly with neither.
- `testcontainers` finds the daemon through `DOCKER_HOST` or the usual socket paths, not through the active `docker context` → set `DOCKER_HOST` for any other socket.
- Every test starts its own container, because a handle in a `static` never drops and so never removes its container → a shared server comes from `STUBE_TEST_DATABASE_URL`; a killed test process leaves its containers behind.
- The change is large (23 groups) because it carries the module contract; groups 17 to 22 can land late without blocking other changes.

## Migration Plan

- Deploy: create a login role without superuser/`BYPASSRLS`, revoke `TEMP` from `PUBLIC` on the database, set `database.url`, start. The runner creates `core`, `core.schema_migrations`, applies `core/db` migrations; the master key file is created on first start.
- Forward-only, schema-only migrations (R23). The binary refuses a database with migrations it does not know.
- Rollback: restore the pre-upgrade database backup (and the key file, if rotated) and start the previous binary. For this first release, rollback is `DROP SCHEMA core CASCADE` plus any `m_*` schemas and deleting the key file.

## Review findings not adopted

- Cross-change row 14 (optional `down` migrations): rejected by R23; migrations are forward-only and other changes drop their down files.
- Finding 3's "reject references to `core.`" in host SQL: adopted as "only the module's own schema may be qualified", which is stricter.

## Open Questions

- Providers for the reserved capabilities `notify`, `mail`, `http_outbound` and `scratch` have no owning change yet; modules declaring them cannot start until one lands (see walkthroughs).
- Per-module database roles to make schema confinement enforceable for in-process modules.
- `ModuleCtx` services are a type map with typed accessors added per change; later changes must follow that pattern.

## Appendix: Module walkthroughs

Each walkthrough maps a module onto the contract above and the contribution types of the other changes; "gap" names what the contract does not yet cover.

**Files.** Capabilities `db, blobs, search, activity, jobs, events, mcp, authz`; protocols `["webdav"]`. REST `RouteSpec`s under `/api/files/v1`; WebDAV `ProtocolMount` at `/dav/files/` (app passwords for desktop clients, R55); `AuthzTypeDef` `files/folder`, `files/file` (inherit via `parent`); `ObjectResolver` for both types; blobs referenced with `Grant::Receipt` after upload; `JobKind` thumbnailing; `EventType` `dev.stube.files.file.created|updated|deleted` with the blob hash in `data`, and a `SnapshotSource` for `dev.stube.files.file` so derived modules can backfill (R67); WebDAV sync tokens embed `ctx.authz().acl_epoch(household)` so an ACL change forces a full resync (R70); `SearchSource` for names and text; `Exporter` writes the original tree under `files/`; `ClientSurface` nav "Files" plus an `open_with` fallback for `*/*`; `ToolSpec`s `files_search`, `files_read`. Gap: none.

**Photos.** Capabilities `db, blobs, search, jobs, events, mcp, authz`; no `requires` (it learns about files from events). `EventSubscriber` with `backfill: true` on `dev.stube.files.file.*` for image MIME types (snapshot records cover files that existed before photos was turned on); it references the same blob with `Grant::Via(file global ID)`, so no module call is needed. `JobKind`s for EXIF/XMP extraction and embeddings; `AuthzTypeDef` `photos/album`; `ObjectResolver` for albums and photos; `Exporter` writes albums as folders with XMP sidecars; household setting `face_recognition` (default off) via `SettingsSchema`. Gap: none.

**Calendar.** Capabilities `db, search, activity, jobs, events, mcp, authz, notify, http_outbound(any), mail`; protocols `["caldav", "webdav-sync"]`; `WellKnownClaim` `caldav` → `/dav/calendar/`. CalDAV via `ProtocolMount` with the shared `stube-dav` helper crate (R58) and app passwords. Reminders: a `RecurringJob` every minute finds due alarms per household and calls `notify`. ICS subscriptions: a `RecurringJob` fetches feeds through the SSRF-guarded `http_outbound` client. Invitations (iTIP/iMIP) use `mail`. `Exporter`/`Importer` for iCalendar; settings `week_start`, `time_zone`; `ObjectResolver` for events and calendars. CalDAV sync tokens (RFC 6578) embed `ctx.authz().acl_epoch(household)`; a token from an older epoch gets `403` with the `valid-sync-token` precondition and the client resyncs (R70). Gaps: no change provides `notify`, `http_outbound` or `mail` yet; calendar cannot start until they exist (fails closed by D2).

**Contacts.** Capabilities `db, search, events, mcp, authz`; protocols `["carddav"]`; `WellKnownClaim` `carddav`. Emits no events: one about a private contact would tell the household that it exists. Birthdays: Contacts contributes a `DateSource`, and Calendar reads it with `ctx.dates()` for each request, as the person who asks (change `calendar-birthdays`). Nothing is copied, so a moved or deleted contact and an ended access count at once. `Exporter`/`Importer` for vCard (RFC 6350); CardDAV sync tokens embed the ACL epoch like CalDAV (R70). Gap: none.

**Notes.** Capabilities `db, blobs, search, activity, events, mcp, authz`. Markdown bodies in `m_notes`, attachments as blobs; `AuthzTypeDef` `notes/note` with sharing; `ObjectResolver`; `Exporter` writes one `.md` file per note with YAML front matter and an `attachments/` folder; settings `default_folder` per account; `ToolSpec`s `notes_search`, `notes_create`. Live co-editing would use client events (SSE) from jobs-and-events. Gap: none.

**Music.** Capabilities `db, blobs, search, jobs, events, mcp, authz, scratch`. Library built from a `backfill: true` subscriber on `dev.stube.files.file.*` (audio MIME types) with `Grant::Via`. Streaming: a `RouteSpec` with `streaming: true` reading through `Blobs::read` with `ByteRange` (HTTP Range, resume). Transcoding: a `JobKind` with a raised per-transaction statement timeout, working files in the `scratch` directory, output stored as a derived blob referenced from the track. `ClientSurface` `open_with` for `audio/*`; `Exporter` writes playlists as M3U8 referencing the exported files. A Subsonic-compatible API would mount at `/dav/music/` (clients append `/rest/…` to the base URL). Gaps: (1) Subsonic-style protocols needing plaintext credentials (`t = md5(password + salt)`) are out of scope for the contract (R66); only the OpenSubsonic `apiKey` extension fits app passwords (R55). (2) The `scratch` capability is reserved (R66) but has no provider yet, so music cannot start until one lands.
