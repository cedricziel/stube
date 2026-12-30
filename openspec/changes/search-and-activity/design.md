# Design

## Context

See proposal.md for motivation; requirements are in `specs/search` and `specs/activity-feed`. This is change 8 of 8; it uses and does not redefine:

- From core-foundation:
  - the module contract: `Module`, `Contributions` (a typed registry, R25), `ModuleCtx`, the `core` pseudo-module (R26), capability declarations (R50), `MODULE_CONTRACT_VERSION` (R49);
  - transactions and tenancy: `TxScope`, `HouseholdTx` / `InstanceTx` (R21), the RLS helpers (R22), `core.household_modules` (R51), `ObjectResolver` / `ObjectSummary` (R52);
  - `[server]` configuration and discovery.
- From authorization: `Authz::check_batch` / `list_objects`, `core/household` permissions (R8).
- From api-gateway:
  - `RouteSpec` / `RouteMeta` (R28) and the sealed `Cursor` helper (R30);
  - idempotency (R29).
- From jobs-and-events:
  - `Jobs` / `Events`, and the contribution types `JobKind`, `RecurringJob`, `EventType` and `EventSubscriber`;
  - the outbox and the dedup keys.
- From mcp-host: `ToolSpec`, `ParityCase` (R42), and untrusted-output marking (R43).

## Goals / Non-Goals

**Goals:**

- One index and one feed for all modules, filtered exactly like direct reads, at query time.
- Search quality that is good without ML (stemmed + exact full-text) and better with it (hybrid).
- Bounded per-request work; nothing a caller cannot see changes what they get, beyond the documented limits in D5.

**Non-Goals:**

- Exact facet counts for callers who can view more than `prefilter_limit` objects.
- Write-time aggregation, per-user materialized feeds, notifications.
- Typo tolerance and synonyms (`pg_trgm`); later change.

## Decisions

### D1. Contracts in `stube-sdk`

Traits return `BoxFuture` (R24). Public structs are `#[non_exhaustive]` with constructors (R49). The accessors `ctx.search()` and `ctx.activity()` return a capability error unless the manifest declares `search` or `activity` (R50). Both are bound to the calling module, so ownership checks run before any write: the global ID's `<module>` segment must equal the caller.

```rust
// stube-sdk::search
#[non_exhaustive] pub struct IndexDocument {
    pub id: GlobalId,                    // calling module's, of a declared SearchSource type
    pub revision: i64,                   // >= 0; WIT s64
    pub title: String,                   // <= 1 KiB
    pub body: String,                    // <= 256 KiB UTF-8
    pub language: Option<String>,        // BCP 47
    pub facets: Vec<Facet>,              // <= 32 keys, <= 64 values each, value <= 256 B
    pub created_at: Timestamp, pub updated_at: Timestamp,
    pub embeddings: Vec<Embedding>,
    pub audience: Option<GlobalId>,      // the collection that decides who finds it (search-everywhere D1)
}
#[non_exhaustive] pub struct Facet { pub key: String, pub values: Vec<String> }   // key [a-z][a-z0-9_-]*
#[non_exhaustive] pub struct Embedding { pub space: String, pub vector: Vec<f32> }
#[non_exhaustive] pub struct EmbeddingSpace { pub name: String, pub dimension: u32, pub max_distance: f32 } // cosine

pub trait Search: Send + Sync {
    fn index<'a>(&'a self, tx: &'a mut HouseholdTx, doc: IndexDocument) -> BoxFuture<'a, Result<(), SearchError>>;
    fn remove<'a>(&'a self, tx: &'a mut HouseholdTx, id: &'a GlobalId, revision: i64) -> BoxFuture<'a, Result<(), SearchError>>;
    fn remove_audience<'a>(&'a self, tx: &'a mut HouseholdTx, collection: &'a GlobalId) -> BoxFuture<'a, Result<(), SearchError>>;
    fn restore_audience<'a>(&'a self, tx: &'a mut HouseholdTx, collection: &'a GlobalId) -> BoxFuture<'a, Result<(), SearchError>>;
    fn query<'a>(&'a self, p: &'a Principal, q: SearchQuery) -> BoxFuture<'a, Result<SearchPage, Problem>>;
}
pub enum SearchError { Capability, InvalidDocument(String), UnknownSpace(String), Storage(String) }

/// Search source: a contribution type (R25), added with `c.add(SearchSource::new(..))`.
#[non_exhaustive] pub struct SearchSource {
    pub type_name: String,               // "<module>/<type>" == authz object type
    pub permission: String,              // default "view" (R8)
    pub spaces: Vec<EmbeddingSpace>,
    pub documents: Arc<dyn DocumentSource>,
    pub audience: Vec<String>,           // collection types that decide who finds a document; empty: each object has its own rule
}
pub trait DocumentSource: Send + Sync {  // pages all current documents for reindex
    fn page<'a>(&'a self, scope: &'a TxScope, cursor: Option<String>) -> BoxFuture<'a, Result<DocumentPage, Problem>>;
}
#[non_exhaustive] pub struct DocumentPage { pub documents: Vec<IndexDocument>, pub next_cursor: Option<String> }

/// Embedding provider hook (ML worker adapter, out of scope); a contribution type too.
pub trait QueryEmbedder: Send + Sync {
    fn space(&self) -> EmbeddingSpace;
    fn embed_query<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<Vec<f32>, SearchError>>;
}

// stube-sdk::activity
pub enum ActivityType { Create, Update, Delete, Add, Remove, Move }
#[non_exhaustive] pub struct NewActivity {
    pub kind: ActivityType,
    pub actor: GlobalId,                 // account, group or service
    pub object: GlobalId,                // calling module's
    pub target: Option<GlobalId>,        // required for Add, Move
    pub origin: Option<GlobalId>,        // required for Remove, Move; optional for Delete
    pub published: Option<Timestamp>,    // clamped to <= transaction time; default transaction time
}
pub trait Activity: Send + Sync {
    fn record<'a>(&'a self, tx: &'a mut HouseholdTx, a: NewActivity) -> BoxFuture<'a, Result<Uuid, ActivityError>>;
    fn feed<'a>(&'a self, p: &'a Principal, q: FeedQuery) -> BoxFuture<'a, Result<FeedPage, Problem>>;
}
pub enum ActivityError { Capability, InvalidActivity(String), Storage(String) }
```

AS2 decisions: `Join`, `Leave`, `Invite`, `Accept`, `Reject` and `Undo` are dropped from v1. Their objects are households, accounts or other activities, which no module owns. A later change can add core-recorded membership activities. `object_name` and the per-activity authorization object are gone; see D7.

WIT (package version = `MODULE_CONTRACT_VERSION`; `transaction` is core-foundation's `db` resource):

```wit
interface search {
  use db.{transaction};
  record facet { key: string, values: list<string> }
  record embedding { space: string, vector: list<f32> }
  record index-document { id: string, revision: s64, title: string, body: string, language: option<string>,
    facets: list<facet>, created-at: string, updated-at: string, embeddings: list<embedding> }
  variant search-error { capability, invalid-document(string), unknown-space(string), storage(string) }
  index: func(tx: borrow<transaction>, doc: index-document) -> result<_, search-error>;
  remove: func(tx: borrow<transaction>, id: string, revision: s64) -> result<_, search-error>;
}
interface activity {
  use db.{transaction};
  enum activity-type { create, update, delete, add, remove, move }
  record new-activity { kind: activity-type, actor: string, object: string, target: option<string>,
    origin: option<string>, published: option<string> }
  variant activity-error { capability, invalid-activity(string), storage(string) }
  record: func(tx: borrow<transaction>, a: new-activity) -> result<string, activity-error>;
}
// contribution record + guest export dispatched by type name
record embedding-space { name: string, dimension: u32, max-distance: f32 }
record search-source { type-name: string, permission: string, spaces: list<embedding-space> }
record document-page { documents: list<index-document>, next-cursor: option<string> }
search-documents: func(type-name: string, cursor: option<string>) -> result<document-page, problem>;
```

### D2. Storage (schema `core`)

There is one forward-only migration, `0001_search_activity.sql`, embedded in `stube-search` (R23). It runs after the migrations of the changes this one depends on.

```sql
CREATE EXTENSION IF NOT EXISTS vector;     -- >= 0.8.0
CREATE EXTENSION IF NOT EXISTS btree_gin;

CREATE TABLE core.search_settings (
  household_id uuid PRIMARY KEY,
  language     regconfig NOT NULL DEFAULT 'simple',
  generation   bigint NOT NULL DEFAULT 1,          -- bumped when a reindex run starts
  updated_at   timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE core.search_pending (                  -- coalescing queue, one row per object
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  kind         text NOT NULL,                       -- "<module>/<type>"
  revision     bigint NOT NULL CHECK (revision >= 0),
  op           text NOT NULL CHECK (op IN ('upsert','delete')),
  refresh      boolean NOT NULL DEFAULT false,      -- true for reindex submissions
  doc          jsonb,
  queued_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, object_id)
);

CREATE TABLE core.search_documents (
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  kind         text NOT NULL,
  revision     bigint NOT NULL,
  title        text NOT NULL,
  body         text NOT NULL,
  language     regconfig NOT NULL,
  facets       jsonb NOT NULL DEFAULT '{}',
  created_at   timestamptz NOT NULL,
  updated_at   timestamptz NOT NULL,
  generation   bigint NOT NULL,                     -- household generation at drain time
  tsv          tsvector NOT NULL,
  PRIMARY KEY (household_id, object_id)
);
CREATE INDEX search_documents_tsv    ON core.search_documents USING gin (household_id, tsv);
CREATE INDEX search_documents_facets ON core.search_documents USING gin (facets jsonb_path_ops);
CREATE INDEX search_documents_browse ON core.search_documents (household_id, updated_at DESC, object_id DESC);
CREATE INDEX search_documents_kind   ON core.search_documents (household_id, kind, generation);

CREATE TABLE core.search_tombstones (
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  revision     bigint NOT NULL,                     -- i64::MAX for event-driven deletes
  deleted_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, object_id)
);

CREATE TABLE core.search_embeddings (
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  space        text NOT NULL CHECK (space ~ '^[a-z][a-z0-9-]{0,47}$'),
  embedding    vector NOT NULL,
  PRIMARY KEY (household_id, object_id, space),
  FOREIGN KEY (household_id, object_id) REFERENCES core.search_documents ON DELETE CASCADE
);
CREATE INDEX search_embeddings_household ON core.search_embeddings (household_id, space);

CREATE TABLE core.search_reindex_runs (
  id           uuid PRIMARY KEY,                    -- UUIDv7
  household_id uuid NOT NULL,
  kind         text,                                -- null = all sources
  generation   bigint NOT NULL,
  state        text NOT NULL CHECK (state IN ('queued','running','completed','failed')),
  requested_by uuid NOT NULL,
  error        text,
  created_at   timestamptz NOT NULL DEFAULT now(),
  finished_at  timestamptz
);
CREATE UNIQUE INDEX search_reindex_active ON core.search_reindex_runs (household_id, coalesce(kind, '*'))
  WHERE state IN ('queued','running');

CREATE TABLE core.activities (
  household_id uuid NOT NULL,
  id           uuid NOT NULL,                       -- UUIDv7
  type         text NOT NULL CHECK (type IN ('Create','Update','Delete','Add','Remove','Move')),
  actor_kind   text NOT NULL, actor_id  uuid NOT NULL,   -- kind = "<module>/<type>"
  object_kind  text NOT NULL, object_id uuid NOT NULL,
  target_kind  text,          target_id uuid,
  origin_kind  text,          origin_id uuid,
  published    timestamptz NOT NULL,
  PRIMARY KEY (household_id, id),
  CHECK ((target_kind IS NULL) = (target_id IS NULL) AND (origin_kind IS NULL) = (origin_id IS NULL))
);
CREATE INDEX activities_feed   ON core.activities (household_id, published DESC, id DESC);
CREATE INDEX activities_object ON core.activities (household_id, object_id, published DESC, id DESC);
CREATE INDEX activities_target ON core.activities (household_id, target_id, published DESC, id DESC) WHERE target_id IS NOT NULL;
CREATE INDEX activities_origin ON core.activities (household_id, origin_id, published DESC, id DESC) WHERE origin_id IS NOT NULL;

-- R22: helper-created policies only. Every table: tenant isolation, plus instance-scope SELECT/DELETE for the R40 purge.
SELECT core.enable_tenant_isolation(t), core.enable_instance_scope(t, ARRAY['SELECT','DELETE'])
FROM unnest(ARRAY['core.search_settings','core.search_pending','core.search_documents','core.search_tombstones',
                  'core.search_embeddings','core.search_reindex_runs','core.activities']::regclass[]) AS t;
```

Embedding spaces live in memory and are built from the `SearchSource` and `QueryEmbedder` contributions at startup. Without a spaces table, no policy outside the R22 helpers is needed. A space name declared twice with different dimensions refuses startup.

At startup, in an `InstanceTx`, the server creates one HNSW index per space. The step is idempotent. The DDL is `CREATE INDEX IF NOT EXISTS search_embeddings_hnsw_<name> ON core.search_embeddings USING hnsw ((embedding::vector(<dim>)) vector_cosine_ops) WHERE space = '<name>'`. If the existing index definition, read from `pg_indexes`, has a different dimension, startup is refused.

### D3. Indexing pipeline

1. **Submit.** `Search::index` validates the document, then takes `pg_advisory_xact_lock_shared(hashtextextended('core.search-index:' || household, 0))`. It upserts `search_pending` (`p` = the queued row) with this merge rule:

   ```sql
   ON CONFLICT (household_id, object_id) DO UPDATE SET … WHERE CASE
     WHEN excluded.op = 'delete' THEN excluded.revision >= p.revision   -- remove(id, rev) replaces a queued upsert at equal revision
     WHEN p.op = 'delete'        THEN excluded.revision >  p.revision   -- a queued delete wins at equal or higher revision
     WHEN excluded.refresh       THEN excluded.revision >= p.revision   -- a refresh never replaces a newer queued upsert
     ELSE                             excluded.revision >  p.revision   -- or equal, see below
   END
   ```
   A rebuild can read a new object before its own submission arrives. That submission has an equal revision, so it replaces the rebuild's row, and with it the turn, as long as the revision is not indexed yet.

 Before the row, it enqueues `core.search-index` with `dedup_key = "drain"`. The enqueue holds a lock for that key until the transaction ends, and a page of a rebuild holds it for all its documents, so taking the row first would deadlock with a page that holds the same object. All of this happens in the caller's `HouseholdTx`. The job is skipped while the module is disabled for the household; rows stay queued.
2. **Drain.** Each batch transaction first reads `g` with `SELECT generation FROM core.search_settings WHERE household_id = $hh FOR SHARE`. That lock conflicts with the reindex start's `UPDATE`, so a batch either commits before `G` exists or waits and reads `G`. A drain that started before a run can therefore never stamp `G − 1` onto documents it writes after the run began. It then claims up to 200 rows with `FOR UPDATE SKIP LOCKED`. Each row runs in its own savepoint and follows these rules:
   - If a tombstone exists with `revision ≥ row.revision`, the row is dropped.
   - `delete`: delete the document (embeddings cascade) and upsert the tombstone at the maximum revision.
   - `upsert` with no document, a newer revision, or an equal revision with `refresh`: write title, body, facets, `tsv`, embeddings and `generation = g`.
   - `upsert` that is otherwise stale: set only `generation = g`, which marks the document live.
   - A `tsvector` size error retries with the body truncated to 64 KiB. Any other per-row error records the error, leaves the row for the next attempt and increments `stube_search_index_failures_total`. The other rows commit.

   When a batch comes back empty, the job opens a final transaction, takes the exclusive advisory lock and checks again. If nothing remains, it calls `complete_in`. This closes the race with submitters that see the running job and dedup into it.

   **Queues and turns.** The index has its own queue `search` with 2 places, and rebuilds (`core.search-run`, `core.search-reindex`) have `search-rebuild` with 1 place, so rebuilds run one household after the other. Neither takes a place from the jobs in `default`, such as reading a new file. A drain gives its place back after 5 batches: one transaction completes the job and enqueues the next with the same key. If the server stops there, one of the two is left. Households then take turns by the fair order of the queue, so two places are enough for many households. A row that is submitted while a drain runs always has a waiting job of its own, because the key only covers jobs that wait; a drain that fails or is killed takes no row with it. A person's change is claimed before the rows of a rebuild (`ORDER BY refresh, queued_at`).

   At most 3 long index transactions are open at once: 2 drains and the rebuild. It was 4 when they shared `default`. The pool of 10 connections therefore keeps its room.

3. **tsv.** The vector is `setweight(to_tsvector(lang, title),'A') || setweight(to_tsvector(lang, body),'C') || setweight(to_tsvector('simple', title),'B') || setweight(to_tsvector('simple', body),'D')`. `lang` maps the BCP 47 primary subtag to a built-in config: da, de, en, es, fi, fr, hu, it, nl, nb/nn/no, pt, ro, ru, sv, tr. Any other tag uses the household language.
4. **Removal.**
   - Inputs: `Search::remove`, or subscriber `core.search-object-deleted`, which matches `dev.stube.*.*.deleted` (R18) and ignores undeclared types.
   - Effect: both write an `op='delete'` pending row. The tombstone needs only the ID, so deleting a never-indexed object works.
   - Cleanup: recurring `core.search-purge` (daily, per household) removes tombstones older than `tombstone_days`.

Multilingual choice: each document gets one stemmed config plus `simple` tokens in the same vector. I rejected one tsvector per language (15× the storage) and language detection, which needs a dependency and guesses wrong on short titles.

### D4. Reindex and generations

1. **Start.** The run's `PUT` or `POST` transaction does `UPDATE search_settings SET generation = generation + 1 RETURNING generation` to get `G`, inserts the run and enqueues `core.search-run`, or `core.search-reindex` when the core started it (`dedup_key = "reindex:<kind or *>"`). A unique index allows one active run per scope for people and one for the core; its violation maps to 409 `reindex-in-progress`.
2. **Page.** The job pages each enabled `SearchSource` in scope through `DocumentSource::page` and submits every document with `refresh = true`.
3. **Complete.** After the last page, the job drains inline. Then, in the final transaction under the exclusive advisory lock, it drains what is left and runs `DELETE FROM search_documents WHERE kind IN (scope) AND generation < G`, leaving out the modules that are off and those it did not page to the end, even if they are on again (turning a module on starts no reindex). It sets the run `completed` and, when a person started it, emits `dev.stube.core.reindex.completed`.

Why live documents survive:

- A resubmitted document at an equal revision gets content and `generation = G` because of `refresh`. This fixes review finding 1.
- Every drain after the run starts stamps `g ≥ G`, so a write made during the run survives the sweep even if paging had already passed it. This fixes finding 4.
- Documents drained before `G` existed were committed before paging started, so paging sees them if they still exist.

### D5. Query, ranking and authorization filtering

A query runs in one `HouseholdTx` minted from the principal (R21). The set of sources in scope, `T`, is the declared sources narrowed by the `type` filter, the token's `<module>:read` scopes and the household's enabled modules (R51).

**Mode selection** depends on the caller's own visibility:

- **Pre-filter:** `list_objects(tx, p, source.permission, type, cursor, 1000)` runs over `T`, paging until done or until the total exceeds `[search] prefilter_limit` (20,000). The visible IDs go into every candidate query as `object_id = ANY($ids)`. Ranks, windows, facets and browse order are then exact (`facets_exact: true`). Cost is O(A) listing plus index scans over A ≤ 20,000 IDs.
- **Post-filter** (A > `prefilter_limit`):
  - Each candidate list is fetched unfiltered (RLS still applies) up to `[search] scan_window` (500) rows. The semantic list looks at `semantic_scan_max` (3,000) and waits `semantic_floor_ms`, see photo-intelligence D20.
  - **All** fetched candidates are checked with `check_batch` in batches of up to 1000. The check count therefore depends only on the number of matches, never on how many pass.
  - Ranks are assigned to the visible survivors only.
  - The response is padded to `[search] post_filter_floor_ms` (250 ms), so check time does not reveal the match count.
  - Residual limit: a visible document ranked below `scan_window` unfiltered matches is unreachable. This only affects callers who can see more than 20,000 objects, who see nearly everything anyway, and is accepted.

**Sources with an audience** (`search-everywhere` D2) take neither path. Their objects have no access rule, so `list_objects` and `check_batch` are not asked about them. Instead the core lists the collections that the caller may view, and one condition in every statement compares each document with them. Other members' documents therefore take no place in `scan_window` or `check_budget` and are in no facet. The same condition refuses a document of such a source that names no collection. A source is left out when the engine fails, answers "all" or lists more than 1,000 collections.

**Lists and ranking:**

- **tsquery:** `websearch_to_tsquery(hh_lang, query) || websearch_to_tsquery('simple', query)`.
- **Lexical list:** ordered by `ts_rank_cd(tsv, tsq, 32)` with weights D 0.1, C 0.2, B 0.4, A 1.0. Ties break on `updated_at DESC, object_id DESC`. Filters are applied in SQL. The visible top 200 are kept.
- **Semantic list:**
  - If the household has at most `[search] exact_scan_max` (50,000) vectors in the space, it does an exact scan, `WHERE space = $s ORDER BY embedding::vector(dim) <=> $qv`, through `search_embeddings_household`, which RLS restricts to the household. The planner is steered away from the shared HNSW index with `SET LOCAL enable_indexscan = off` on that statement.
  - Above that threshold, it uses HNSW with `hnsw.iterative_scan = relaxed_order`, `hnsw.ef_search = 200` and `hnsw.max_scan_tuples = 200000`.
  - Either way, results beyond `max_distance` are dropped and the visible top 200 are kept. This fixes finding 11's recall problem for small households.
- **Fusion:** `score(d) = Σ_L 1/(60 + rank_L(d))` over the visible lists. Ties break on `updated_at DESC, object_id DESC`. Ranked results are capped at 200 items.
- **Browse** (no `query`): keyset on `(updated_at, object_id)` descending. In post-filter mode it scans in batches of 4 × `limit` up to `[search] check_budget` (2000) checks. A full page then looks ahead for one renderable document before it reports a next page (`search-browse-tail` D1): post-filter shares the same `check_budget` with the page fill; pre-filter bounds the lookahead to `check_budget` rows after the batch that filled the page.

**Rendering (R52):**

- The page's IDs are passed to each module's `ObjectResolver::resolve`, one call per module. IDs the resolver drops are skipped and the page is refilled from the next candidates.
- Items are `ObjectSummary` plus `snippet`, built with `ts_headline(lang, left(body, 16384), tsq, 'MaxFragments=2,MaxWords=20,MinWords=5')` and cut to 300 characters.
- Because authorization is checked against the object itself and resolved at query time, re-sharing or moving needs no resubmit. A deleted object stops matching as soon as its tuples go, before the tombstone job runs. This fixes finding 6 for search.

**Facets** are computed with a SQL aggregate over the visible set in pre-filter mode, and tallied over visible scanned candidates in post-filter mode. Totals are never returned.

### D6. Cursors (R30)

Cursors are sealed by the gateway's `Cursor` helper, which uses AEAD and binds the account or link, the household, the `operationId` and the query fingerprint (SHA-256 of normalised parameters without `cursor` and `limit`). Any decode failure or binding mismatch returns 400 `urn:stube:problem:search:invalid-cursor`. The payload holds only data about items the caller was shown:

- **Ranked:** 64-bit hashes of the object IDs already shown (at most 200 × 8 B). The next page recomputes the visible fused list and takes the next `limit` unseen items. No item repeats even when new documents shift ranks; a newly indexed document may appear on a later page.
- **Browse and feed:** the keyset of the last shown item (`(updated_at, id)` or `(published, id)`), or of the last activity of the last shown aggregate. A feed request scans at most 20,000 candidates, fetching one more only to learn whether older ones remain, and authorizes only the scanned rows. If more visible groups remain, the cursor follows the last emitted group. Otherwise, when older candidates remain, it follows the last scanned row, so an empty capped scan still continues to older visible activity. An exhausted scan, even of exactly 20,000 hidden rows, has no continuation. The cursor is AEAD-encrypted and caller, household, endpoint and query bound; its presence reveals that more candidates exist, but no hidden identifier or timestamp.
- **Bursts at the scan boundary:** a burst is shown whole or not yet. When older candidates remain and the trailing group could still absorb the next one (it is under 1,000 members, of an aggregating type, and the next candidate lies within its 10-minute and 60-minute windows), the page withholds that group. The cursor then follows the last scanned row, so the scan always moves forward, and carries the withheld activities' IDs (at most 999, packed as raw 16-byte IDs in base64url, about 21 KiB before sealing and under 30 KiB as a request target). The next request reloads them by household and ID, takes their slots from its 20,000-row authorization budget, reauthorizes them against current scopes, enablement and tuples together with the next scanned rows, and groups the lot newest first; members the caller may no longer view drop out. A burst that starts a scan, or spans several, is therefore never split: each request authorizes at most 20,000 rows and the burst is shown once, whole, when a group closes. A full group, a non-aggregating type or a timeline gap closes the group at once. When more finalized groups than `limit` remain, the cursor follows the last emitted group and carries nothing, so the unseen suffix is rescanned. Cursors without a carry keep decoding. Only filter parameters bind the cursor; `limit` does not.
- **When a browse page is full or the scan stops:** a page that is full looks ahead before it answers (`search-browse-tail`). One renderable document beyond the last shown item (a witness) gives a cursor after the last shown item; a scan that provably reached its end with none gives `next_cursor` `null`, the same as no tail; a bound spent before either is known (post-filter `check_budget`, or the pre-filter lookahead of `check_budget` rows) keeps the cursor, so the next request, with a fresh bound, can still reach what lies beyond. That last case is the only one where a cursor may lead to an empty or partial page. A page that found nothing has `next_cursor` `null`. The cursor never skips past hidden rows it could not show. That is the price of R30; only post-filter callers (more than 20,000 visible objects) can hit the post-filter bound.

### D7. Activities: recording, visibility, rendering, aggregation

- **Record.** The call validates required properties per type (D1) and clamps `published` to `min(given, transaction_timestamp())`. It inserts into `core.activities` and publishes `dev.stube.core.activity.created`, with data equal to the AS2 JSON with IDs only, through the outbox in the same `HouseholdTx`.
- **Visibility.** Checked at read time on current tuples. A non-Delete needs `view` on the object, plus on target and origin when present. A Delete needs `view` on its origin. Nothing is frozen at write time, so moving a file into a private folder hides its history immediately. This fixes finding 6 for activities.
- **Deletion.** Subscriber `core.activity-object-deleted` (`dev.stube.*.*.deleted`) deletes the object's non-Delete activities in the event's transaction. No user-named data is stored, so nothing needs redacting.
- **Rendering.** Objects, targets and origins come from module resolvers as `{"id", "type":"Object", "name": title, "url": web_url, "stube:summary": ObjectSummary}`. A Delete's object is `{"type":"Tombstone","id"}`. Actors come from the core account resolver as `{"type":"Person","id","name"}`; if the account is no longer a member, `name` is omitted. Service actors use `"type":"Service"`.
- **Aggregation** runs at read time over the visible stream. An activity `b` merges into open group `g` when all of these hold:
  - same actor, same type ∈ {Create, Add, Update, Remove, Delete}, same `object_kind`, target and origin;
  - `g.oldest.published − b.published ≤ 10 min` and `g.newest.published − b.published ≤ 60 min`;
  - `|g| < 1000`.

  The aggregate ID is `urn:uuid:` + UUIDv5(namespace `stube-activity-group`, newest member ID ‖ oldest member ID ‖ count). It is unique and stable for the same visible group, and never equals a member's ID, which fixes AS2 `id` uniqueness. The aggregate's `object` is `{"type":"Collection","totalItems":n,"items":[≤10]}`, with `published` the newest time and `startTime` the oldest.

- **Envelope.**

  ```json
  { "@context": ["https://www.w3.org/ns/activitystreams", {"stube": "https://stube.dev/ns#"}],
    "type": "OrderedCollectionPage", "id": "<request URL>", "partOf": "<public_url>/api/v1/activity",
    "orderedItems": [ … ], "next": "<URL with cursor>", "next_cursor": "…" }
  ```

  `orderedItems` replaces the generic `items` for this endpoint, as R65 decides. `next_cursor` is kept so the generic Dart pagination helper works.

### D8. Endpoints, tools and permissions

| Route / tool                                 | `RouteMeta` (R28)                                         | Authorization                                                    |
| -------------------------------------------- | --------------------------------------------------------- | ---------------------------------------------------------------- |
| `GET /api/v1/search`, tool `core_search`     | read, `extra_scopes: [core:read]`                         | source permission on each object; resolver                       |
| `GET /api/v1/activity`, tool `core_activity` | read, `extra_scopes: [core:read]`                         | D7; `?object=` first checks `view`, 404 if denied                |
| `GET /api/v1/search/settings`                | read, `extra_scopes: [core:read]`                         | `view` on `core/household`                                       |
| `PUT /api/v1/search/settings`                | write, `extra_scopes: [core:admin]`, idempotency `Replay` | `manage` on `core/household`                                     |
| `POST /api/v1/search/reindex`                | write, `extra_scopes: [core:admin]`, idempotency `Replay` | `manage` on `core/household`                                     |
| `GET /api/v1/search/reindex/{id}`            | read, `extra_scopes: [core:admin]`                        | `manage` on `core/household`; another household's ID → 404 (RLS) |

Denied `manage` returns 403 because members can see their household. Both tools are `ToolSpec` contributions of the `core` pseudo-module (R26, R44), each with a `ParityCase` (R42). Their outputs mark titles, names and snippets as untrusted (R43). Settings and reindex are REST-only; the reason is stated in the search spec.

Discovery adds the top-level object `"search": {"full_text": true, "languages": [...], "semantic_spaces": [{"name","dimension"}]}` (R41).

### D9. Purges, retention and module enablement

- **Household deletion (R40, R69).** Subscriber `core.search-household-deleted` (`dev.stube.core.household.deleted`) runs in an `InstanceTx`. It only enqueues the instance job `core.search-household-purge` (`household_id` NULL, `dedup_key = "household-purge:<hh>"`). Like every instance-scope subscriber, it retries with capped backoff and never dead-letters. The job walks the seven tables and deletes ~1,000 rows per `InstanceTx` (`DELETE … WHERE ctid IN (SELECT ctid … WHERE household_id = $hh LIMIT 1000)`), committing after each batch so the xmin horizon keeps moving, until no rows remain. Instance jobs are never cancelled by the household purge (R40), so data cannot be stranded, and a rerun resumes where the last one stopped.
- **Module purge (R51).** The core deletes the module's queued rows, tombstones, documents (embeddings with them) and activities through `stube_search::purge_module`, inside the module purge's own transaction and under the (household, module) lock (core-foundation D14). Nothing is deleted after the purge: the module may be on again by then, and the rows carry no write time a cutoff could use.
  - The queue goes first. Deleting a row the drain has claimed waits for that drain, and the later statements see what it indexed.
  - A reindex run is a core job the purge does not wait for. It submits a page only while the module is on, holding the lock's shared side, so a page read before the purge is dropped. It also drops a page whose module choice was written since the page read began, so a read that spans a whole purge and the module being turned on again is not submitted: a purge needs the module turned off, and each write of the choice moves `updated_at`.
  - `core.search-module-purged` and the `core.search-module-purge` job stay as no-ops, so that a delivery position or a job of an earlier build is neither a stuck lane nor an unknown kind. They go one release later.
- **Disabled modules** are filtered out of `T` and the feed at read time, and skipped by the index drain and by reindex. Their data is kept.
- **Retention.** Recurring `core.activity-purge` (daily, per household) deletes activities older than `activity_retention_days` in batches of 10,000.

### Problem types

| Type                                            | Status | Used when                                                                                         |
| ----------------------------------------------- | ------ | ------------------------------------------------------------------------------------------------- |
| `urn:stube:problem:search:invalid-cursor`       | 400    | cursor undecodable or bound to another caller, household, endpoint or query (search and activity) |
| `urn:stube:problem:search:semantic-unavailable` | 400    | `mode=semantic`, or a `space` without a query embedder                                            |
| `urn:stube:problem:search:unsupported-language` | 400    | settings language not in discovery's `languages`                                                  |
| `urn:stube:problem:search:reindex-in-progress`  | 409    | a person's run for the same scope is queued or running                                            |

Core types used: `validation` 400, `unauthenticated` 401, `forbidden` 403, `household-required` 403, `not-found` 404, `idempotency-key-reused` 422. The `search` namespace is reserved by R26.

### Configuration (`[search]`, registered by `stube-search`, R45)

| Key                       | Default | Rule                                                             |
| ------------------------- | ------- | ---------------------------------------------------------------- |
| `prefilter_limit`         | 20000   | 0–100,000                                                        |
| `scan_window`             | 500     | 100–2,000                                                        |
| `semantic_scan_max`       | 3000    | 2,000–20,000                                                     |
| `check_budget`            | 2000    | 100–10,000                                                       |
| `post_filter_floor_ms`    | 250     | 0–2,000                                                          |
| `semantic_floor_ms`       | 1000    | 0–5,000                                                          |
| `exact_scan_max`          | 50000   | ≥ 0                                                              |
| `tombstone_days`          | 7       | ≥ 1                                                              |
| `activity_retention_days` | 365     | ≥ 30, else startup fails naming `search.activity_retention_days` |

### Events and jobs

- **Emits:**
  - `dev.stube.core.activity.created` (subject = object global ID; not client-visible);
  - `dev.stube.core.reindex.completed` (subject = `stube:core:household:<id>`; client-visible, read permission `manage`; only for a run that a person started; data: the run and its type).
- **Subscribers:**
  - `core.search-object-deleted` and `core.activity-object-deleted` (`dev.stube.*.*.deleted`);
  - `core.search-household-deleted` (`dev.stube.core.household.deleted`, `InstanceTx`, enqueues only);
  - `core.search-module-purged` (`dev.stube.core.module.purged`).
- **Job kinds:** `core.search-index`, `core.search-run`, `core.search-reindex`, `core.search-household-purge` (instance), `core.search-module-purge`, `core.search-purge` (recurring), `core.activity-purge` (recurring).

### Data portability

Nothing is written to disk. The search index and embeddings are derived data, rebuilt by reindex, and are not exported. Activities are household data. They are readable as ActivityStreams 2.0 through `GET /api/v1/activity`, and a future `Exporter` contribution (R56) can emit them as an AS2 `OrderedCollection` JSON file in the household export ZIP.

## Risks / Trade-offs

- [Post-filter callers may lose results beyond `scan_window`, or get an early end of a feed when `check_budget` finds nothing] → only callers who see more than 20,000 objects; both limits are configurable; documented in D5 and D6.
- [Padding post-filter responses adds latency] → only in post-filter mode, 250 ms floor.
- [Read-time aggregation and resolver calls cost per page] → bounded by `limit`, the check budget and one resolver call per module per page.
- [Mixed-language households get stemming for one language only] → `simple` tokens keep exact matches working.
- [Event-driven deletes use revision `i64::MAX`, so a recreated object with the same ID would stay tombstoned] → UUIDv7 IDs are never reused; tombstones expire after `tombstone_days`.
- [A large household purge takes many batches] → 1,000-row transactions keep vacuum effective; the job is deduplicated and resumable.

## Migration Plan

1. This change lands after changes 1–7 (R1). It requires pgvector ≥ 0.8 and `btree_gin`. Without them, `/readyz` fails and names the missing extension.
2. The forward-only migration creates the tables. Startup creates the HNSW indexes per declared space.
3. When modules add search sources, admins run a reindex. A fresh install needs no backfill.

Rollback follows R23: restore the pre-upgrade backup and the previous binary. Search data is derived, so after a later re-upgrade a reindex rebuilds it.

## Review findings not adopted

- **Finding 3, padding every query.** Only post-filter responses are padded. Pre-filter cost depends on the caller's own visible set and the matches inside it, so padding it would add latency and hide nothing.
- **Finding 10, actor IDs after account removal.** Kept as bare IDs. An account global ID is an opaque UUID, not a name. The name is resolved at read time and dropped once the account leaves the household. Rewriting history would break aggregation and the `activity.created` events already delivered.

## Open Questions

- The default values of `prefilter_limit`, `scan_window` and `post_filter_floor_ms` need tuning on the authorization perf dataset once modules index data. Tuning changes no spec or task.
