# Design

## Context

`stube-sdk` today holds only `Module { manifest() }` and `Registry`. Implementation order: core-foundation (1), api-gateway (2), identity (3), this change (4), jobs-and-events (5), mcp-host (6). From earlier changes this one uses: `Principal`, `Role`, `GlobalId`, `TxScope`, `ctx.begin(&scope) -> HouseholdTx`, `InstanceTx` (core crates only), the RLS helpers `core.enable_tenant_isolation`, `core.enable_instance_scope`, `core.current_household()`, `core.in_instance_scope()`, the typed `Contributions` registry, the `CoreModule` pseudo-module, `ObjectResolver` (core-foundation); `RouteSpec`/`RouteMeta`, idempotency modes, the sealed-cursor helper and the `/changes` helper (api-gateway); `core.accounts`, `core.memberships` and token signing/verification (identity). Event emission waits for jobs-and-events and MCP tools for mcp-host (D15). Motivation: proposal.md.

## Goals / Non-Goals

**Goals:**

- One evaluation engine for every module, with read-your-writes inside a request and no stale result after commit.
- Declarations that are plain data, so a future WASM module can send them over WIT unchanged.
- Measured latency: folder depth 20 within the targets in `permission-checks`.

**Non-Goals:**

- Distributed cache coherence beyond what the per-household revisions give (they live in Postgres, so replicas agree).
- Reverse indexes (Leopard-style) or materialised permission sets.
- Eager expiry: expired tuples are filtered at read time; a daily prune job (D17) removes them.

## Decisions

### D1. Crates and contracts

- `stube-sdk` (contracts only): `Authz` trait, `LinkTokenIssuer` trait, `AuthzTypeDef` (a `Contribution` type, `#[non_exhaustive]`, builder), `ObjectRef`, `SubjectRef`, `TupleKey`, `TupleWrite`, `Access`, `AuthzError`, `ListedObjects`. Modules reach the engine through `ctx.authz() -> Result<&dyn Authz, Problem>`, which requires the manifest capability `authz` (R50).
- `stube-authz` (core crate, never a module dependency): `schema`, `store`, `engine`, `cache`, `sharing`, `links`, `groups`, `audit`, `http` (route specs), `mcp` (tool specs), `migrations/`. Its own declarations (`core/household`, `core/group`, `core/account`, `core/link`), routes, tools, events, jobs and the `[authz]` config section are contributed through `CoreModule`.
- `stube-identity` implements `LinkTokenIssuer` and accepts link tokens in its `/api` verifier (R37). `stube-authz` implements core-foundation's `LinkLookup` (R61), which that verifier calls. The binary wires both directions.

```rust
pub trait Authz: Send + Sync {
    fn check<'a>(&'a self, tx: &'a mut HouseholdTx, p: &'a Principal, permission: &'a str, object: &'a ObjectRef) -> BoxFuture<'a, Result<bool, AuthzError>>;
    fn check_batch<'a>(&'a self, tx: &'a mut HouseholdTx, p: &'a Principal, permission: &'a str, objects: &'a [ObjectRef]) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>>; // ≤ 1000
    fn access<'a>(&'a self, tx: &'a mut HouseholdTx, p: &'a Principal, required: &'a str, object: &'a ObjectRef) -> BoxFuture<'a, Result<Access, AuthzError>>;
    fn list_objects<'a>(&'a self, tx: &'a mut HouseholdTx, p: &'a Principal, permission: &'a str, type_: &'a str, cursor: Option<&'a str>, limit: u16) -> BoxFuture<'a, Result<ListedObjects, AuthzError>>;
    fn list_subjects<'a>(&'a self, tx: &'a mut HouseholdTx, object: &'a ObjectRef, permission: &'a str) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>>;
    fn write<'a>(&'a self, tx: &'a mut HouseholdTx, actor: &'a Principal, add: &'a [TupleWrite], remove: &'a [TupleKey]) -> BoxFuture<'a, Result<(), AuthzError>>;
    fn remove_object<'a>(&'a self, tx: &'a mut HouseholdTx, actor: &'a Principal, object: &'a ObjectRef) -> BoxFuture<'a, Result<(), AuthzError>>;
    fn acl_epoch<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>>;
    fn check_removed<'a>(&'a self, tx: &'a mut HouseholdTx, p: &'a Principal, permission: &'a str, objects: &'a [ObjectRef]) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>>; // ≤ 1000, D11
}
// TupleWrite { key: TupleKey, expires_at: Option<OffsetDateTime> }   -- None = permanent
// ListedObjects { all_objects: bool, items: Vec<Uuid>, next_cursor: Option<String> }   -- cursors are the gateway's sealed strings (`Cursors`, R30)
// AuthzError: Invalid(Vec<FieldError>) | BatchTooLarge 400; HouseholdRequired, Forbidden 403; Undeclared, Internal 500 (fail closed)

pub trait LinkTokenIssuer: Send + Sync {
    // signs kind=link, sub=stube:core:link:<id>, hh, aud=<public_url>/api, scope, 10 min, no refresh
    fn issue<'a>(&'a self, household: HouseholdId, link_id: &'a GlobalId, scopes: &'a Scopes) -> BoxFuture<'a, Result<IssuedToken, Problem>>;
}
```

WIT mapping (principal and transaction are implicit in the host call context, so a WASM module cannot check on behalf of someone else):

```wit
interface authz {
  record object-ref { type-name: string, id: string }
  record subject-ref { type-name: string, id: string, relation: option<string> }
  record tuple-key { object: object-ref, relation: string, subject: subject-ref }
  record tuple-write { key: tuple-key, expires-at: option<u64> }
  record listed-objects { all-objects: bool, items: list<string>, next-cursor: option<string> }
  enum access { allowed, forbidden, not-found }
  check: func(permission: string, object: object-ref) -> result<bool, authz-error>;
  check-batch: func(permission: string, objects: list<object-ref>) -> result<list<bool>, authz-error>;
  access: func(required: string, object: object-ref) -> result<access, authz-error>;
  list-objects: func(permission: string, type-name: string, cursor: option<string>, limit: u16) -> result<listed-objects, authz-error>;
  list-subjects: func(object: object-ref, permission: string) -> result<list<subject-ref>, authz-error>;
  write: func(add: list<tuple-write>, remove: list<tuple-key>) -> result<_, authz-error>;
  acl-epoch: func() -> result<u64, authz-error>;
  remove-object: func(object: object-ref) -> result<_, authz-error>;
}
```

### D2. Type-definition schema (`AuthzTypeDef` contribution)

```rust
#[non_exhaustive]
pub struct AuthzTypeDef {
    pub name: String,                 // local name "folder"; registered as "<module>/<name>"
    pub relations: Vec<RelationDef>,
    pub permissions: Vec<PermissionDef>,
    pub visibility: String,           // permission deciding not-found vs forbidden (D10)
    pub share_roles: Vec<ShareRole>,  // empty = not shareable
}
pub struct RelationDef { pub name: String, pub allowed: Vec<SubjectType> }
pub struct SubjectType { pub type_name: String, pub relation: Option<String> }
pub struct PermissionDef { pub name: String, pub union: Vec<Term> }
pub enum Term {
    Ref(String),                                  // relation (direct) or permission (computed userset) on the same object
    Arrow { tupleset: String, computed: String }, // "parent->view" (tuple-to-userset)
    Household(String),                            // "household:manage": permission on the object's own household
}
pub struct ShareRole { pub relation: String, pub implies: String }
```

`Household(p)` is a tuple-to-userset with an implicit tupleset: every object belongs to exactly one household, so no `household` tuple is stored. WIT: the same records with `variant term { ref(string), arrow(tuple<string, string>), household(string) }`; modules return `list<authz-type-def>` from their contribution export.

```rust
c.add(AuthzTypeDef::new("folder")
    .relation("parent", [S::type_("files/folder")])
    .relation("owner", [S::ACCOUNT])
    .relation("editor", S::SHAREES)           // account, group#member, household#edit, household#view
    .relation("viewer", S::SHAREES_AND_LINK)  // + core/link
    .permission("edit", ["owner", "editor", "parent->edit"])
    .permission("view", ["viewer", "edit", "parent->view"])
    .permission("delete", ["owner", "parent->delete"])
    .permission("share", ["owner", "parent->share", "household:manage"])
    .visibility("view")
    .share_role("viewer", "view")
    .share_role("editor", "edit"));
```

Startup validation (all errors collected, then abort): relation and permission names `[a-z][a-z0-9_]*`, local type names the global ID type segment `[a-z][a-z0-9-]*` (at most 32 characters) so every type has global IDs; malformed terms kept by the builder; no type declared twice; type prefix equals the contributing module id, `core/*` only from `CoreModule`; relation/permission name collision; every `Ref` resolves; `Arrow.tupleset` is a relation and `Arrow.computed` exists on every type it accepts; `Household(p)` names a `core/household` permission; computed-userset graph acyclic per type; `visibility` is a permission (only the core's subject-only types `core/account` and `core/link` have none); share roles name a relation accepting the sharee set and a permission to imply, and every permission of the type that reaches the role's relation through `Ref` terms must be `implies` or reach it (no escalation: sharing that role cannot grant more than the sharer must hold); `household:` terms on `core/household` itself count as computed-userset edges for the cycle check; a type with share roles has `share` and `edit`-or-`view`; userset subjects limited to `core/group#member` and `core/household#{view,edit}`.

Built-ins (R8):

| type                        | relations                                               | permissions                                                                                                                                                                                                                              |
| --------------------------- | ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `core/household`            | `owner`, `admin`, `member`, `guest` (virtual, D3)       | `view`, `view_members` = all roles; `edit` = owner + admin + member; `manage`, `manage_members`, `manage_join_rules`, `manage_service_accounts`, `manage_groups`, `view_audit` = owner + admin; `own`, `manage_owners`, `delete` = owner |
| `core/group`                | `member: [account, group#member]`, `manager: [account]` | `view = member + manager + household:manage`, `manage = manager + household:manage`                                                                                                                                                      |
| `core/account`, `core/link` | —                                                       | —                                                                                                                                                                                                                                        |

### D3. Memberships are resolved virtually, not mirrored

The four `core/household` relations read identity's `core.memberships` (instance-scope table) rather than tuples. Identity stays the single source of truth (no dual write, backfill or repair); a role change is one row update; and the caller's role is already in `Principal.membership_role`, which identity's verifier reads live per request, so most evaluations need no query. Evaluations for another subject (explain, `list_subjects`) read the membership row in an `InstanceTx`. Cost: one `VirtualRelation` node kind and triggers on identity's table (D4).

### D4. Storage (schema `core`, owned by `stube-authz`)

```sql
CREATE TABLE core.authz_tuples (
  id               uuid PRIMARY KEY,                -- UUIDv7; doubles as share id
  household_id     uuid NOT NULL REFERENCES core.households(id),
  object_type      text NOT NULL,                   -- 'files/folder'
  object_id        uuid NOT NULL,
  relation         text NOT NULL,
  subject_type     text NOT NULL,
  subject_id       uuid NOT NULL,
  subject_relation text,                            -- NULL = direct subject
  expires_at       timestamptz,
  created_at       timestamptz NOT NULL DEFAULT now(),
  created_by       uuid,                            -- NULL = system
  CONSTRAINT authz_tuples_key UNIQUE NULLS NOT DISTINCT
    (household_id, object_type, object_id, relation, subject_type, subject_id, subject_relation));
CREATE INDEX authz_tuples_by_subject ON core.authz_tuples
  (household_id, subject_type, subject_id, relation, object_type) INCLUDE (object_id, subject_relation, expires_at);
CREATE INDEX authz_tuples_by_relation ON core.authz_tuples
  (household_id, relation, subject_type, object_type) INCLUDE (object_id, subject_id);   -- arrow wildcard seeds (D7)
CREATE INDEX authz_tuples_by_expiry ON core.authz_tuples (household_id, expires_at) WHERE expires_at IS NOT NULL;   -- D16
SELECT core.enable_tenant_isolation('core.authz_tuples');
SELECT core.enable_instance_scope('core.authz_tuples');   -- membership purge trigger, prune job, household purge

CREATE SEQUENCE core.authz_revision_seq;
CREATE TABLE core.authz_revisions (
  household_id uuid PRIMARY KEY, revision bigint NOT NULL,      -- any tuple or membership change (check cache)
  membership_revision bigint NOT NULL, acl_epoch bigint NOT NULL DEFAULT 0,
  expiry_watermark timestamptz NOT NULL DEFAULT '-infinity');      -- latest expiry folded into acl_epoch (D16)
CREATE TABLE core.authz_type_revisions (
  household_id uuid, object_type text, revision bigint NOT NULL, PRIMARY KEY (household_id, object_type));
-- both: enable_tenant_isolation + enable_instance_scope

-- statement trigger on authz_tuples: revision = nextval(seq) per touched household.
-- write()/remove_object() also bump authz_type_revisions for every type whose listable permissions read the
-- written object types (closure compiled from the schema), and acl_epoch when a written relation is in the
-- closure of some type's visibility permission (D16).

-- core.memberships (identity): (household_id, account_id, role, created_at, PK (household_id, account_id)), instance scope.
CREATE TRIGGER authz_memberships_rev AFTER INSERT OR UPDATE OR DELETE ON core.memberships
  FOR EACH STATEMENT ...;  -- revision, membership_revision = nextval; acl_epoch += 1
CREATE TRIGGER authz_memberships_purge AFTER DELETE ON core.memberships FOR EACH ROW ...;
  -- deletes tuples with subject OLD.account_id in OLD.household_id, revokes links it created, audits each (actor_type 'system')
  -- amendment (issue #1447): its `owner` tuples move to core.authz_held_tuples, and an AFTER INSERT on
  -- core.memberships writes them back. remove_object, a tuple removal, the module purge and the account or
  -- household delete drop them there, so nothing withdrawn returns. A generic relation list is not needed:
  -- `owner` is what every module writes for the creator, and every other relation is a grant.

CREATE TABLE core.groups (
  id uuid PRIMARY KEY, household_id uuid NOT NULL REFERENCES core.households(id),
  name text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
  created_by uuid NOT NULL, created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (household_id, name));
-- tenant isolation + instance scope; members and managers are tuples core/group:<id>#member|manager@…

CREATE TABLE core.share_links (
  id uuid PRIMARY KEY, household_id uuid NOT NULL REFERENCES core.households(id),
  object_type text NOT NULL, object_id uuid NOT NULL, relation text NOT NULL,
  token_hash bytea NOT NULL UNIQUE,        -- SHA-256 of the 32-byte secret
  password_hash text,                      -- Argon2id PHC string
  expires_at timestamptz NOT NULL, revoked_at timestamptz,
  failed_attempts int NOT NULL DEFAULT 0, window_started_at timestamptz,
  created_by uuid NOT NULL, created_at timestamptz NOT NULL DEFAULT now());
-- tenant isolation + instance scope (redeem looks the hash up before the household is known)

CREATE TABLE core.authz_audit (
  id uuid PRIMARY KEY, household_id uuid NOT NULL, occurred_at timestamptz NOT NULL DEFAULT now(),
  actor_type text NOT NULL CHECK (actor_type IN ('account','link','system')), actor_id uuid, client_id text, request_id text,
  action text NOT NULL CHECK (action IN ('tuple.added','tuple.updated','tuple.removed','link.created','link.revoked','link.redeemed','link.redeem_failed')),
  object_type text NOT NULL, object_id uuid NOT NULL, relation text,
  subject_type text, subject_id uuid, subject_relation text, expires_at timestamptz);
CREATE INDEX authz_audit_by_object ON core.authz_audit (household_id, object_type, object_id, occurred_at DESC);
CREATE INDEX authz_audit_by_time   ON core.authz_audit (household_id, occurred_at DESC);

CREATE TABLE core.authz_removed_tuples (                -- D11: tuples of removed objects, kept 30 days
  LIKE core.authz_tuples INCLUDING DEFAULTS,
  removed_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id));
CREATE INDEX authz_removed_tuples_by_object ON core.authz_removed_tuples (household_id, object_type, object_id);
-- enable_tenant_isolation + enable_instance_scope (prune, household purge)
-- tenant isolation + instance scope; guard trigger core.authz_audit_guard() BEFORE UPDATE OR DELETE OR INSERT:
--   UPDATE always raises; DELETE raises unless core.in_instance_scope();
--   INSERT in instance scope raises unless actor_type = 'system'
```

No policy is written by hand (R22); append-only semantics are enforced by the guard trigger, which is not a policy. Global ID `stube:files:folder:<uuid>` ↔ (`files/folder`, `<uuid>`); the string form never reaches the table. Module tuples live here, not in `m_<module>`, because arrows cross module boundaries (`core/group`, `core/household`) and one index serves all evaluation.

Writes: validate against the compiled schema, then `INSERT … ON CONFLICT ON CONSTRAINT authz_tuples_key DO UPDATE SET expires_at = EXCLUDED.expires_at WHERE authz_tuples.expires_at IS DISTINCT FROM EXCLUDED.expires_at RETURNING id, (xmax = 0) AS inserted` and `DELETE … RETURNING`. Audit: `tuple.added` for inserts, `tuple.updated` for an expiry change, `tuple.removed` for deletes; no entry for no-ops. Adding a tuple always sets its expiry to the given value (`None` = permanent).

### D5. Evaluation

Subject expansion, memoised per transaction and **cleared by every `write`/`remove_object` in that transaction**:

```
S(principal):
  if kind == Link: link := share_links.load(principal.link_id)          -- R20 GlobalId
                   return valid(link) ? {core/link:L} : {}
  a := core/account:principal.account_id
  S := {a} ∪ household_usersets(role)                                     -- member -> {H#view, H#edit}; guest -> {H#view}
  frontier := {a}; depth := 0
  while frontier ≠ ∅ and depth < 32:                                      -- nested groups; S doubles as visited set
     g := groups whose 'member' tuples name a frontier element (unexpired)
     new := {core/group:x#member | x ∈ g} \ S;  S ∪= new; frontier := new; depth++
  if depth == 32 and frontier ≠ ∅: S.truncated := true                    -- counted as depth_exceeded
  return S
```

Object walk:

```
check(obj, perm, S, role, depth, path) -> (bool, tainted):
  if depth > 32: mark depth_exceeded; return (false, tainted=true)
  if (obj, perm) ∈ path: mark cycle; return (false, tainted=true)
  if memo/cache has key(rev, S_hash, obj, perm): return (hit, false)
  def := schema[obj.type].lookup(perm)                    -- unknown -> Err(Undeclared)
  if def is virtual household relation: return (role == def, false)
  if def is relation: r := direct(obj, [perm], S)
  else:
    r := any Household(p) in def.union with role_has(role, p)               -- no query
      or direct_any(obj, [relations among Ref terms], S)                    -- one probe
      or any Ref(p) permission: check(obj, p, …, depth+1, path+(obj,perm))
      or any Arrow(ts, c): for parent in tupleset(obj, ts): check(parent, c, …, depth+1, path+(obj,perm))
  tainted := any child tainted and r == false
  if not tainted and not S.truncated: store r in memo (and in the shared cache if tx not dirty)
  return (r, tainted)
```

Expiry is compared with `clock_timestamp()`, not the transaction start (`now()`), so a long transaction does not keep a grant past its expiry. Group nesting is truncated only when a probe past depth 32 still finds new groups. A walk evaluates at most 2000 nodes (`MAX_NODES`): cut results are not memoised, so a wide graph near the depth limit could otherwise revisit shared ancestors along exponentially many paths; past the budget it denies, counted like a depth cut. `stube_authz_depth_exceeded_total` counts checks that end denied after such a cut or with truncated group nesting. A type reached through a tuple but no longer declared denies that branch only; the top-level object and permission must be declared. A `false` whose subtree hit a cycle cut or the depth limit is never memoised or cached, so a later check that starts closer to the grant computes it afresh. `true` results are always safe to cache. `role` is the principal's role, or for explain/another subject, that subject's membership role (D3). Folder depth 20 costs ≈ 21 index probes cold and none warm; siblings share ancestors' cached answers. `check_batch` shares one memo. Explain runs without short-circuit and without cache, recording every node.

`check_batch` gives the answers of `check` and reads the tuples of all its objects together, a few queries per level of the schema, as `check_batch_as` does (`photos-identical-once`). An object whose walk could be cut by a cycle or a limit is still walked on its own. A page of 1,000 photos took 1.36 s one by one and takes 36 ms at once (debug build, nothing cached). Near the depth limit the answer can only grant less than before: what an earlier object of the batch remembered no longer carries a later one past the limit.

### D6. Consistency and cache

- Each **top-level** check, listing or explanation reads `authz_revisions.revision` (one primary-key probe) before any tuple read, and uses it in every cache key. Revisions come from a global sequence, so a rolled-back number is never reused and a later commit always yields a new key.
- READ COMMITTED is sufficient: tuple reads in a walk see data at least as new as the revision read first. An entry may therefore contain data newer than its tag, never older, so a reader can be served a commit slightly early, never a revoked grant late.
- After `write`/`remove_object` the transaction is dirty: the memo and `S` are cleared, and the transaction stops reading and writing the shared cache. That gives read-your-writes and keeps uncommitted state out of the shared cache.
- Shared check cache: `moka` keyed `(household, revision, subject set, object, permission) → bool` (the full set, not a hash, so no collision can grant), 200 000 entries, TTL 60 s, entry expiry shortened to the earliest `expires_at` seen while computing it, memo hits included, measured against the database clock read with the revision. The per-transaction memo keeps each node's earliest expiry and voids the entry from then on; a subject set is re-expanded once a membership it rests on expired; the memo is dropped past 100 000 entries.
- Every tuple write locks its household's revision row until commit, so writes per household serialise: `write` and `remove_object` take that lock before they touch tuples (taking it only in the statement trigger, after the tuple rows, would let two writers deadlock), and multi-household statements lock in household order. Revisions never move back (`GREATEST`). `TRUNCATE` of the authz tables is refused outside instance scope, since it bypasses RLS and the revision triggers. Measured by the perf test.

### D7. `list_objects`

Result `{ all_objects, items, next_cursor }`:

1. If a satisfied `Household(p)` term is reachable from `permission` through `Ref` terms only on the target type, return `all_objects: true` and no items: the principal holds the permission on every object of that type, and the module enumerates its own table. Example: an admin listing `files/folder#share`.
2. Otherwise reverse-walk. Seeds: objects with a `direct` tuple naming an element of S (`authz_tuples_by_subject`), plus, for each type U on which step 1 holds for permission c, a wildcard "every U holds c". Propagate along the compiled reverse graph: `Ref(p)` on the same object; `Arrow(ts, c)` on X means find objects with a `ts` tuple pointing at an object already holding `c`, batched with `subject_id = ANY($ids)`, or, for a wildcard, all `ts` tuples whose subject type is U (`authz_tuples_by_relation`). Continue to a fixpoint or depth 32.
3. Sort the IDs of the target type and cache the set under `(household, type_revision(target), membership_revision, S_hash, permission)`. The type revision changes only when tuples of types the target's permissions read are written, so a photo sync does not invalidate an album listing. The shared `moka` set cache is weighed by bytes (64 MiB) and stores sets up to 100 000 IDs. A clean transaction may also retain candidate sets up to 4 MiB total, including larger sets. That memo is cleared when the authz revision changes or the transaction writes tuples.
4. Page by `object_id > last_id` and re-verify the candidates, which guards against reverse-graph bugs and changes between pages. They are verified a page at a time, a few tuple queries per level of the schema, and answer as `check` does: the same rules, subject set, snapshot and check cache. A candidate whose walk could be cut (a cycle, the depth limit or the node limit) is walked on its own with `check`, so a limit never grants. Cursors are sealed by the gateway's cursor helper (R30) and bound to (principal, household, endpoint, query). They carry `last_id`, an ID the caller was shown. A changed type revision recomputes the set and continues after `last_id`.

### D8. `list_subjects`

Forward expansion (Zanzibar `Expand`): collect direct subjects of every relation reached through `Ref` and `Arrow`. Expand `core/group#member` recursively. Expand household usersets and `Household(p)` terms through `core.memberships`, read in an `InstanceTx`. Return accounts and links, deduplicated. A link is returned only while it is neither revoked nor expired: a revoked link keeps its tuple when its creator leaves the household, and `check` already gives it nothing.

### D9. Principals

`Principal` is defined by core-foundation (R20). `User`, `Service` and `Agent` evaluate as `core/account:<account_id>`. `Link` evaluates as `core/link:<uuid of link_id>` and has no role. `household_id = None` (instance-admin tokens): every authz endpoint returns 403 `household-required`, and `Authz` methods return an error. Link principals are refused by the sharing, groups, audit, check and SSE endpoints (403 `forbidden`). They cannot reach `/mcp`, which accepts only `Agent` tokens.

### D10. Not found, forbidden and existence

`access(p, required, obj)` evaluates `required`. If that is false, it evaluates the type's `visibility` permission and returns `Allowed`, `Forbidden` (visible) or `NotFound`. Before any core endpoint acts on an object, the sharing service calls the owning module's `ObjectResolver::resolve` (R52; it filters by `view`). An empty result means 404 `not-found`, whether the object is missing or invisible. An admin sharing a nonexistent ID therefore gets 404, not 403.

### D11. Object deletion

Modules call `remove_object(obj)` in the transaction that deletes the object. It deletes every tuple where the object is the object or the subject, revokes the object's share links, and audits each removal. The module walkthroughs and the Files/Photos changes must call it. A task adds a debug-build check that flags tuples whose object `ObjectResolver` no longer knows.

The object's own deleted tuples (those with the object as object, not those naming it as subject, which belong to other objects) are copied into `core.authz_removed_tuples` in the same statement (`WITH d AS (DELETE … RETURNING *) INSERT … (columns) SELECT … WHERE object = removed object`), and all removals are audited in one batched statement. `check`, `check_batch`, `access`, `list_objects`, `list_subjects` and explain never read that table, so a removed object's tuples grant nothing on live objects. Only `check_removed(p, permission, objects)` reads it: it evaluates the permission with the same engine, taking each removed object's own tuples (and those of removed ancestors reached through arrows, as long as each child was removed before its parent: a parent removed first takes the child's `parent` tuple with it, unretained, so the child had no parent when it was removed; the epoch reset of every removal resyncs such clients anyway) from `authz_removed_tuples` and everything else, including groups and memberships, from the live graph. The gateway's `AuthzChangeFilter::was_visible` calls it with `view` so `/changes` returns a `destroyed` id only to a principal who could view the object when it was deleted (api-gateway D-changes). Rows are kept for the 30-day change-log retention window and deleted by the prune job (D17). The table is tenant-isolated and is deleted by the household purge. `check_removed` is an additive `Authz` method (module contract minor bump), with a matching `check-removed` function in `authz.wit`.

### D12. Sharing

- **What a share is.** A tuple whose relation is a declared share role and whose subject is a sharee. Sharees are an account, `core/group#member`, or the household: `audience` `members` maps to `core/household:H#edit`, `everyone` to `core/household:H#view`.
- **Valid subjects.** Account subjects must be current members of the household, and group subjects must be groups of the household. Otherwise the request fails with 400 `validation`. This prevents pre-granting access to people who have not joined.
- **Share id.** The share id is the tuple id.
- **Creating a share.**
  1. Resolve the object (D10).
  2. Check `access(share)`, then `check(role.implies)`.
  3. Replace any other share-role tuple for the same (object, subject), reusing its id.
  4. Upsert.
- **Changing a share.** `PATCH /shares/{id}` with `If-Match`. Sharing again also changes a role, but it grants whether or not the share still exists, so it can bring back a share that was removed after the client read it.
  1. Resolve the object and check `access(share)`, as for creating.
  2. Take the household's tuple lock and read the share again. Gone is 404; an `etag` other than the one sent is 412.
  3. Check the permission the resulting role implies and that the subject still belongs to the household.
  4. Update the tuple in place: id, `created_at` and `created_by` stay. A subject with another share on the object is 409, since the two would become one.
  - The `etag` is a digest of id, role, audience and expiry, so it needs no column. A client can tell from its presence that the server takes the change.
- **Revoking a share.** The role is read under the same lock, so a role change that commits first does not save the share. `DELETE /shares/{id}` accepts only tuples whose relation is a share role and whose subject is not `core/link`. Anything else returns 404, so `parent`, `owner` and group-membership tuples cannot be deleted through it.
- **Shared with me.** `?subject=me` returns share-role tuples whose subject is in S(principal). It omits objects of modules disabled for the household (D14).
- **Groups.**
  - Creation needs household `manage_groups`. It writes the row and a `manager` tuple for the creator.
  - Members may be accounts or groups: `PUT /groups/{id}/members/{member_id}` takes a global ID, which allows nesting.
  - Deleting a group removes the row and every tuple where the group is the object or the subject.

### D13. Share links

- **Token and URL.** The token is 32 random bytes from the OS CSPRNG, base64url-encoded and shown once. Only its SHA-256 is stored: the secret has high entropy, so a fast hash is enough and allows an indexed lookup. The URL is `<public_url>/s/#<token>` (R37): the token stays in the fragment, out of server logs (RFC 6750 §5.3), and the client posts it to redeem.
- **Create.** Writes the `core.share_links` row and the tuple `(object, role.relation, core/link, link_id)` with the link's expiry. It uses idempotency mode `ReplaySealed` (R29).
- **Redeem** (`POST /api/v1/share-links/redeem`, anonymous, so Idempotency-Key is ignored per R29):
  1. Read the live link by token hash. A link without a password has nothing to guess, so opening it counts nothing and a whole family can open it at once.
  2. If the link has a password, take one of its 5 places before checking: lock the row, count one more in `failed_attempts` and commit. A wrong password keeps its place for the 15-minute window; a right one clears the wrong tries and leaves the places of checks still running; a check that never ran gives its place back. When every place is taken and no check runs, the answer is 429 at once. While checks run, the try waits for a place without holding a connection, up to 5 s including the start of its check, then gets 429 with `Retry-After: 5`. At most 32 tries wait per link and 128 in all; more get that answer at once. Taking a place, checking and settling run in a task of their own, so a client that leaves neither leaks a place nor makes a wrong password free. The places are in the database; which of them are running is known to one server process, and another process that finds them taken answers 429.
     The check uses Argon2id with RFC 9106 §4's second recommended parameter set (t=3, p=4, m=64 MiB). A process-wide semaphore allows at most 2 concurrent verifications.
  3. On success, open `ctx.begin(&scope)` for the link's household, write the audit entry, and call `LinkTokenIssuer::issue` with scope `<module>:read`, plus `<module>:write` when the role implies the type's `edit`. A failure is audited as `link.redeem_failed`.
- **Using the token.** Identity's verifier calls `LinkLookup::lookup(link_id)` for every request with a link token. `stube-authz` implements it with one primary-key read of `core.share_links` in an `InstanceTx` and returns `LinkState { household_id, revoked, expires_at, scopes }`. `revoked` is true when `revoked_at` is set, which includes links revoked by `remove_object` or the membership purge. `scopes` are derived from the link's role exactly as at redemption. The verifier answers 401 for `None`, `revoked`, `expires_at` in the past, or a `household_id` that differs from the token's `hh`; otherwise it returns a `Link` principal. S(link) re-checks the row too, so revocation takes effect at once.
- **Listing.** `GET /share-links?object=` needs `share` on the object. Without `object`, it needs household `manage` and lists every live link in the household, including those of removed members.
- **Removed members.** The membership purge trigger revokes the links a removed member created.

### D14. Per-household module enablement (R51)

Tuples and declarations of a module disabled for a household are kept. `Authz` methods still evaluate them, so core services and a re-enabled module see unchanged state. The core endpoints hide them as the gateway hides the module's routes:

- check, shares, share links and redeem treat objects of a disabled module's types as 404 `not-found`;
- `?subject=me` and the audit listing omit them;
- MCP tools behave the same.

A module that is not compiled in has no declarations. Its tuples stay in the table but are never evaluated: a check on its types fails closed with an undeclared-type error. They are removed by the module purge (`dev.stube.core.module.purged` subscriber, D17).

### D15. HTTP, MCP, problems and sequencing

Routes are registered as `RouteSpec`s through `CoreModule`:

| route                        | `extra_scopes` | idempotency    |
| ---------------------------- | -------------- | -------------- |
| check, audit, list endpoints | `core:read`    | —              |
| shares and groups mutations  | `core:write`   | `Replay`       |
| share-link creation          | `core:write`   | `ReplaySealed` |
| redeem                       | anonymous      | —              |

The audit list and `GET /share-links` without `object` additionally require `core:admin` (R34).

Permissions:

- Explain mode and `subject` require household `manage`.
- The audit endpoint requires `view_audit`.
- Group create, rename and delete require `manage_groups`; member changes require group `manage`.

Groups 1–12 in tasks.md need only changes 1–3. Groups 13–14 depend on jobs-and-events, and group 15 on mcp-host. Each has a `Requires:` line naming the target group by number and title.

MCP tools:

- `core_authz_check` is read-only.
- `core_share`, `core_update_share`, `core_unshare` and `core_revoke_share_link` are destructive. They require confirmation and an `idempotency_key`.
- A Files account confirmation for `core_share` authorizes creation only. Roll back any replacement under the household lock so a concurrent or expiring grant survives unchanged.
- No `core_create_share_link` tool. A share link's token is an anonymous bearer (RFC 6750) that makes household data reachable outside the household for up to 365 days, and the create response is the only place it appears. Confirmation protects honest clients only, so an MCP client that ignores it would walk away with that bearer. Creating links is REST-only (R43), like household export and module toggling in core-foundation (D14, D17). Revoking a link narrows access, so `core_revoke_share_link` stays.
- `core_list_shares` is read-only.
- Each tool has a `ParityCase` (R42). Confirmation protects honest clients from model mistakes, not against a malicious client. Object titles are never put into confirmation messages.

Problem types (all from the core registry; this change adds no slugs):

| situation                                                                                                                        | type                                       | status |
| -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ | ------ |
| malformed ID, unknown role, past expiry, non-member subject, batch > 1000                                                        | `urn:stube:problem:validation`             | 400    |
| link password missing or wrong (`WWW-Authenticate: Stube-Link-Password realm="share-link"`, extension `password_required: true`) | `urn:stube:problem:unauthenticated`        | 401    |
| token without household                                                                                                          | `urn:stube:problem:household-required`     | 403    |
| visible object, missing permission; link principal on core authz endpoints                                                       | `urn:stube:problem:forbidden`              | 403    |
| invisible, nonexistent or disabled-module object; unknown, expired or revoked link token                                         | `urn:stube:problem:not-found`              | 404    |
| link attempt limit or Argon2 queue full (`Retry-After`)                                                                          | `urn:stube:problem:rate-limited`           | 429    |
| `Idempotency-Key` reused with another body                                                                                       | `urn:stube:problem:idempotency-key-reused` | 422    |

### D16. ACL epoch (R31)

`authz_revisions.acl_epoch` moves to a fresh value of `authz_revision_seq` (so a value handed out by a transaction that rolled back is never reused) in any transaction that does one of the following in that household:

- writes or removes a tuple whose relation lies in the compiled closure of some type's `visibility` permission, except a relation the type declares structural (`AuthzTypeDef::structural_relation`);
- changes a membership;
- calls `remove_object`.

A structural relation (Files' `parent` on `files/folder` and `files/file`) evidences where an object lives, not a grant: creating or moving a node writes only that tuple, so excluding it keeps creates, moves and renames out of the epoch and lets a client follow them through `/changes` (`created`, `updated`, `destroyed`) instead of a full resync. It stays in the permission and list closures, so `parent->view` inheritance is unchanged; a share, a revocation, a role change, a group nesting write, a membership change, `remove_object` or a tuple expiry still moves the epoch.

`Authz::acl_epoch(tx)` returns the epoch of the transaction's household (the household R70 names; a module cannot read another household's). Modules read it through `ctx.authz()` to invalidate their own protocol sync tokens, such as WebDAV sync, CalDAV and CardDAV (R70). The gateway's `/changes` helper reads it the same way and returns 410 `cannot-calculate-changes` for states from an older epoch. Expiry of a tuple changes visibility without a write, so expiry counts as a change too. `authz_revisions.expiry_watermark` records the latest expiry instant already folded into the epoch. `acl_epoch(tx)` first runs, under the revisions row lock:

```sql
UPDATE core.authz_revisions r SET acl_epoch = nextval('core.authz_revision_seq'), expiry_watermark = now()
 WHERE r.household_id = $hh AND EXISTS (
   SELECT 1 FROM core.authz_tuples t
    WHERE t.household_id = $hh
      AND (t.object_type, t.relation) IN (SELECT * FROM unnest($closure_types, $closure_relations))
      AND t.expires_at > r.expiry_watermark AND t.expires_at <= now())
RETURNING acl_epoch;
```

and returns the stored epoch when nothing matched. The probe matches `(object type, relation)` pairs of the visibility closure, never bare relation names. Folding locks the revision row like a write, so callers read the epoch late in long transactions. A visibility tuple that passed `expires_at` therefore moves the epoch on the first epoch read after it expired, exactly as deleting it would, and every sync token issued before that is rejected (410 on `/changes`, invalid sync token for WebDAV, CalDAV and CardDAV). The partial index `authz_tuples_by_expiry (household_id, expires_at) WHERE expires_at IS NOT NULL` keeps the probe to an index range scan. The daily prune (D17) still deletes long-expired tuples; that delete bumps the epoch again, which costs one extra resync at most.

The gateway's `/changes` is filtered per object: `created` and `updated` ids pass `check(view)`, and a `destroyed` id is returned only when `check_removed(view)` (D11) says the caller could view the object at deletion. The epoch reset sits on top of that filter. The filter hides objects the caller cannot see now; it cannot retract objects a client already synced, nor announce objects newly shared with it. A changed epoch, from a visibility write, a membership change, `remove_object` or a visibility tuple passing `expires_at`, forces the full resync that covers both.

### D17. Configuration, events and retention

Section `[authz]` is registered by `stube-authz` (R45) and read from `stube.toml` or `STUBE_AUTHZ_*`. Its only key is `audit_retention_days` (default 365, minimum 1).

Once jobs-and-events lands (tasks group 13), the sharing service writes these events to the outbox in the same `HouseholdTx`, with `source` `/households/<hh>/core`:

| type                                                                      | subject                       | data                                             |
| ------------------------------------------------------------------------- | ----------------------------- | ------------------------------------------------ |
| `dev.stube.core.share.created` / `.updated` (role or expiry) / `.deleted` | `stube:core:share:<tuple id>` | `object`, `subject`, `audience`, `role`, `expires_at` |
| `dev.stube.core.link.created` / `.deleted` (revoked)                      | `stube:core:link:<id>`        | `object`, `role`, `expires_at` (never the token) |
| `dev.stube.core.group.created` / `.updated` / `.deleted`                  | `stube:core:group:<id>`       | `name`                                           |

A share event's `audience` is `members` or `everyone` for a household share and null otherwise, because both audiences have the same `subject`. A `.deleted` event carries the share as it was. Removing an object deletes its share tuples without a share event; the object's own events tell consumers.

Consumed (tasks group 14), each subscriber running in an `InstanceTx` (R40):

- Purge subscribers do not dead-letter (R69). Each one enqueues an instance job, deduplicated per household, that does the bulk deletion outside the delivery transaction.
- `dev.stube.core.household.deleted` → `core.authz-household-purge` deletes the household's tuples, revisions, links, groups and audit rows.
- `dev.stube.core.module.purged` → `core.authz-module-purge` deletes, in that household, the tuples that name one of the module's types as object or subject, and the retained tuples of its removed objects, and revokes the share links to its objects. Each deleted tuple is audited as a system removal and the ACL epoch moves. Its instance job is never dead-lettered (R69: unlimited attempts), is deduplicated per household, module and event, deletes in `HouseholdTx` batches of at most 1,000 tuples, 1,000 links and 1,000 retained tuples until none of them changes a row, and touches only what was written up to the purge event's `created_at`, because the owner may have turned the module on again before it runs.
  - Every insert sets `created_at` and `removed_at` to `clock_timestamp()`. The column default `now()` is the start of the writing transaction, which can precede the purge. Accepted trade-off: the cutoff is the start of the purge transaction, so a write between that start and its commit counts as later and is kept.
  - Creating and revoking a link take the household lock before they touch the link row, as tuple writes do. A creation that waits for the cleanup is stamped after it and counts as later; a revocation cannot deadlock with it.
  - `write` and `share` keep the row, and its `created_at`, when the key already exists, so the cleanup removes a key granted again after the purge. That needs an object whose ID comes back after a purge. No shipped module has one: files folders, files and mounts, photos assets and albums, and music tracks, albums, artists and playlists get a UUIDv7 when their row is inserted and reuse it only by reading the module's own rows, which the purge deletes. None derives its ID from the household, the account or the content, and no request chooses one. Before a module adds such an object, `write` and `share` must renew `created_at`.
- `dev.stube.core.membership.removed` is not consumed: the purge trigger already ran in identity's transaction.

Recurring instance job `core.authz.prune` runs daily. It deletes:

- audit rows older than `audit_retention_days`;
- tuples that expired more than 30 days ago;
- links expired or revoked more than 30 days ago;
- `authz_removed_tuples` rows removed more than 30 days ago (D11).

### D18. Performance

The reference dataset is seeded by `stube-authz/tests/support/perf_seed.rs` with a fixed RNG seed:

- 10 households, each with 50 accounts and 12 groups nested up to 3 levels;
- a `perf/folder` type declared as in D2;
- 100 000 folders in fan-out-5 trees whose spine reaches depth 20;
- shares on 2 % of folders;
- about 1.1 M tuples in total.

Workload, all random accounts:

- 1000 positive checks of `view` at depth 20, where a group share at the root grants access;
- 1000 negative checks, which walk the full chain.

Test `perf::check_p99_depth_20` is `#[ignore]` and runs via `make perf-authz` in CI job `authz-perf` on Postgres 16 on the same host. It fails above p99 10 ms cold (cache disabled) or 0.5 ms warm. It also prints, without gating:

- `list_objects` first-page latency;
- the same during a concurrent tuple-write stream on another type;
- single-write latency.

### Tables owned

Schema `core`:

- tables `authz_tuples`, `authz_revisions`, `authz_type_revisions`, `share_links`, `authz_audit`, `groups`;
- sequence `authz_revision_seq`;
- trigger functions `authz_bump_revision`, `authz_purge_account`, `authz_audit_guard`;
- triggers on `core.memberships`.

### Data portability

Tuples, links and audit entries are server metadata in Postgres. Nothing lands on disk outside the database, and user files stay readable without it. `stube-authz` contributes an `Exporter` (R56) that writes the household's shares and groups as JSON Lines `{object, relation, subject, expires_at}` with global IDs. Tokens and password hashes are never exported.

**Link-only share roles** (module contract 1.49). A share role must accept every sharee, so an object that was meant for links alone could also be shared with a person. `AuthzTypeDef::link_share_role` declares a role whose relation accepts `core/link` only; startup checks that. The relation's subject types are what every tuple write is validated against, so no share, role change, tool or module write can get round it, and the share routes answer with the `/role` pointer before that. `ShareRole` is `non_exhaustive`, so the new `link_only` field and builder are additive. WIT: `link-only: bool` on the share role record.

## Risks / Trade-offs

- [Per-household revision row serialises tuple writes] → household write rates are low; the perf test reports write latency.
- [Usersets limited to groups and household roles] → adding arbitrary userset subjects later means recursive subject checks for those relations only.
- [`list_objects` cold first page recomputes the set] → bounded by household size, cached per type revision, and the perf test prints it.
- [`all_objects` shifts enumeration to the module] → only for permissions an admin holds household-wide, where the module's own table is the cheapest enumeration anyway.
- [Instance-scope policies widen what an `InstanceTx` can touch] → only core crates can open one. The redeem lookup selects by a 256-bit hash.
- [Argon2 at 64 MiB × 2 concurrent = 128 MiB] → bounded by the semaphore, and queue overflow returns 429.
- [Triggers on identity's table couple migrations] → authz migrations run after identity's. Trigger names are prefixed `authz_`.

## Migration Plan

1. Forward-only, schema-only migrations (R23): `0001_tuples` (tuples, revisions, type revisions, sequence, trigger), `0002_audit`, `0003_memberships_hooks`, `0004_groups`, `0005_share_links`. They are applied at startup after core-foundation's and identity's migrations.
2. No backfill: tuples start empty, and memberships need none (D3).
3. Rollback: restore the pre-upgrade database backup and run the previous binary. Later destructive schema changes use expand/contract across two releases.

## Review findings not adopted

- _Resolve `Household` grants in `list_objects` through a module enumerator_ (review #6): replaced by the `all_objects` flag (D7). It is exact, needs no new contribution type, and leaves enumeration to the module that owns the table.
- _Cap Argon2 at OWASP parameters_: replaced by RFC 9106 §4 parameters plus a concurrency cap, since the proposal cites RFC 9106.

## Open Questions

1. **Membership change plus check in one transaction**: unsupported in v1, because the role comes from the token. Revisit if identity needs it.
2. **`check_batch`, `access`, `remove_object`, `acl_epoch` and `Term::Household`**: additions to the contract's `Authz` API and rewrite set, defined here.
