# Design

## Context

See proposal.md for motivation. This is change 5 in the implementation order (after core-foundation, api-gateway, identity, authorization; before mcp-host). It relies on:

- core-foundation: `ModuleCtx`, host-minted `TxScope` and `ctx.begin(&scope)` returning `HouseholdTx`; `InstanceTx` (in `stube-db`, core crates only); the RLS helpers `core.enable_tenant_isolation`, `core.enable_instance_scope`, `core.current_household()`, `core.in_instance_scope()`; the typed `Contributions` registry; the `CoreModule` pseudo-module; capability declarations; `core.household_modules`; the forward-only migration runner; testcontainers support; and the pool defaults (`idle_in_transaction_session_timeout = 60s`, `statement_timeout = 30s`).
- api-gateway: `RouteSpec`/`RouteMeta`, `Idempotency`, the sealed-cursor helper, problem responses, OpenAPI.
- identity: `Principal`, the revoked-`sid` check, and the `household.deleted` and `membership.removed` events.
- authorization: `Authz::check`, `core/household#manage`.

The MCP job tools are specified here but land after mcp-host (tasks group 10).

## Goals / Non-Goals

**Goals:**

- One Postgres-only mechanism for background work, inter-module events and client push; no extra infrastructure.
- Predictable behavior under a single household's bulk import (100k photos) on a small machine; no household can delay another household's jobs or event deliveries by more than its fair share.
- Contribution types and services in `stube-sdk` that map to WIT (JSON payloads as strings, transactions as resource handles), `#[non_exhaustive]` with builders (R49).

**Non-Goals:**

- Throughput beyond a few hundred jobs/s and events/s per instance.
- Weighted fairness by job cost, job dependencies, workflow orchestration.
- Strict causal order of events across concurrent transactions (D7 states the guarantee).
- Persisting SSE per-client state on the server (clients hold their `Last-Event-ID`).

## Decisions

### D1. Tables and ownership (schema `core`)

`stube-jobs` owns `core.jobs`, `core.job_schedules`, `core.events`, `core.event_subscriptions`, `core.event_lanes`, `core.event_household_heads`, and the sequence `core.event_position`. It ships forward-only migrations `0001_jobs.sql`, `0002_jobs_finished.sql` (the partial index `core.prune` deletes through), `0003_events.sql`, `0004_event_backfill.sql`, `0005_event_backfill_generation.sql` and `0006_jobs_admin_listing.sql` (R23).

```sql
CREATE TYPE core.job_state AS ENUM
  ('scheduled','pending','running','succeeded','dead','cancelled');

CREATE TABLE core.jobs (
  id               uuid PRIMARY KEY,               -- UUIDv7
  household_id     uuid REFERENCES core.households(id) ON DELETE CASCADE, -- NULL = instance job (R17)
  queue            text NOT NULL,
  kind             text NOT NULL,                  -- '<module>.<name>'
  module           text NOT NULL,                  -- owning module id, for R51 skip/purge
  payload          jsonb NOT NULL,
  priority         smallint NOT NULL DEFAULT 0 CHECK (priority BETWEEN -1 AND 1),
  vstart           bigint NOT NULL DEFAULT 0,      -- fair-queuing virtual start (D4)
  state            core.job_state NOT NULL,
  attempt          integer NOT NULL DEFAULT 0,
  max_attempts     integer NOT NULL DEFAULT 10,
  run_at           timestamptz NOT NULL DEFAULT now(),
  dedup_key        text,
  schedule_id      uuid,
  claim_token      uuid,                           -- new per claim; fences heartbeat/complete (D5)
  lease_expires_at timestamptz,                    -- not indexed: heartbeats stay HOT
  cancel_requested boolean NOT NULL DEFAULT false,
  error_code       text CHECK (error_code ~ '^[a-z][a-z0-9-]{0,63}$'), -- no free text (D6)
  created_at       timestamptz NOT NULL DEFAULT now(),
  updated_at       timestamptz NOT NULL DEFAULT now(),
  finished_at      timestamptz
) WITH (fillfactor = 70, autovacuum_vacuum_scale_factor = 0.02);
CREATE INDEX jobs_claim   ON core.jobs (queue, vstart, priority DESC, id) WHERE state = 'pending';
CREATE INDEX jobs_bucket  ON core.jobs (queue, household_id, priority, vstart DESC NULLS LAST) WHERE state = 'pending'; -- NULLS LAST: see D4
CREATE INDEX jobs_due     ON core.jobs (run_at) WHERE state = 'scheduled';
CREATE INDEX jobs_running ON core.jobs (queue) WHERE state = 'running';
CREATE INDEX jobs_admin_list ON core.jobs (household_id, id DESC);
CREATE INDEX jobs_admin_state_list ON core.jobs (household_id, state, id DESC);
CREATE UNIQUE INDEX jobs_dedup ON core.jobs (household_id, kind, dedup_key) NULLS NOT DISTINCT
  WHERE dedup_key IS NOT NULL AND state IN ('scheduled','pending');

CREATE TABLE core.job_schedules (
  id            uuid PRIMARY KEY,
  household_id  uuid REFERENCES core.households(id) ON DELETE CASCADE,
  module        text NOT NULL,
  name          text NOT NULL,                 -- '<module>.<name>'
  kind          text NOT NULL,
  payload       jsonb NOT NULL,
  cron          text NOT NULL,                 -- 5-field
  timezone      text NOT NULL DEFAULT 'UTC',
  per_household boolean NOT NULL DEFAULT false, -- fan out (household_id NULL only)
  next_run_at   timestamptz NOT NULL,
  enabled       boolean NOT NULL DEFAULT true,
  UNIQUE NULLS NOT DISTINCT (household_id, name)
);

CREATE SEQUENCE core.event_position;
CREATE TABLE core.events (
  id           uuid PRIMARY KEY,               -- CloudEvents id, UUIDv7
  household_id uuid NOT NULL,                  -- no FK: events outlive the household row (D9)
  txid         xid8 NOT NULL DEFAULT pg_current_xact_id(),
  seq          bigint GENERATED ALWAYS AS IDENTITY,
  position     bigint UNIQUE,                  -- NULL until sequenced (D7); instance-wide, never sent to clients
  household_position bigint,                   -- NULL until sequenced; dense per household, the SSE id (D8)
  type         text NOT NULL,
  module       text NOT NULL,
  subject      text NOT NULL,
  collection   text,                           -- '<module>/<type>' for StateChange
  coll_state   text,
  envelope     jsonb NOT NULL,                 -- full CloudEvent
  created_at   timestamptz NOT NULL DEFAULT now()
) WITH (fillfactor = 80);
CREATE INDEX events_unsequenced ON core.events (txid, seq) WHERE position IS NULL;
CREATE INDEX events_household   ON core.events (household_id, position);
CREATE UNIQUE INDEX events_household_position ON core.events (household_id, household_position);

CREATE TABLE core.event_household_heads (      -- per-household SSE head, written only by the sequencer
  household_id uuid PRIMARY KEY,               -- no FK, like core.events (D9)
  head         bigint NOT NULL                 -- highest household_position assigned
);

CREATE TABLE core.event_subscriptions (        -- one row per subscriber: the scan watermark
  subscriber    text PRIMARY KEY,              -- '<module>.<name>'
  scanned       bigint NOT NULL,               -- highest position routed into lanes
  last_seen_at  timestamptz NOT NULL           -- refreshed every 60 s by running servers
);

CREATE TABLE core.event_lanes (                -- one cursor per (subscriber, household)
  subscriber       text NOT NULL REFERENCES core.event_subscriptions ON DELETE CASCADE,
  household_id     uuid NOT NULL,
  position         bigint NOT NULL,            -- last handled
  target           bigint NOT NULL,            -- highest matching position routed
  attempt          integer NOT NULL DEFAULT 0,
  first_failed_at  timestamptz,
  next_attempt_at  timestamptz NOT NULL DEFAULT now(),
  error_code       text,
  claim_token      uuid,
  lease_expires_at timestamptz,
  PRIMARY KEY (subscriber, household_id)
) WITH (fillfactor = 70);
CREATE INDEX lanes_due ON core.event_lanes (next_attempt_at) WHERE position < target;
```

RLS comes from the core-foundation helpers only (R22). No policy is written by hand, and `FORCE ROW LEVEL SECURITY` is applied by the helpers:

```sql
SELECT core.enable_tenant_isolation('core.jobs');
SELECT core.enable_instance_scope('core.jobs', ARRAY['SELECT','INSERT','UPDATE','DELETE']);
SELECT core.enable_tenant_isolation('core.job_schedules');
SELECT core.enable_instance_scope('core.job_schedules', ARRAY['SELECT','INSERT','UPDATE','DELETE']);
SELECT core.enable_tenant_isolation('core.events');
SELECT core.enable_instance_scope('core.events', ARRAY['SELECT','UPDATE','DELETE']);
SELECT core.enable_tenant_isolation('core.event_lanes');
SELECT core.enable_instance_scope('core.event_lanes', ARRAY['SELECT','INSERT','UPDATE','DELETE']);
SELECT core.enable_instance_scope('core.event_subscriptions', ARRAY['SELECT','INSERT','UPDATE','DELETE']);
SELECT core.enable_tenant_isolation('core.event_household_heads');
SELECT core.enable_instance_scope('core.event_household_heads', ARRAY['SELECT','INSERT','UPDATE']);
```

Household work runs in `HouseholdTx` and sees only its own rows: enqueue, publish, job handler and subscriber transactions, the lane cursor advance (D7), and household admin queries. Instance rows (`household_id NULL`) never match `core.current_household()`. The following run in `InstanceTx`: claiming, promotion, reaping, schedules, sequencing, lane routing and claiming, pruning, the SSE live tail, instance-admin queries, and instance-scope subscribers such as purges (R40). `core.jobs` and `core.job_schedules` are the only tenant tables with nullable `household_id` (R17).

Bloat control: heartbeats touch only `lease_expires_at`, which is not indexed, so those updates are HOT. Fillfactor and per-table autovacuum settings absorb state transitions and the one position write per event.

### D2. `stube-sdk` contracts (WIT-expressible)

All async methods return `BoxFuture` (R24). All structs are `#[non_exhaustive]` with builders (R49). Contribution types go into the typed `Contributions` registry (R25) and are validated at startup:

- A kind or type must carry the declaring module's prefix.
- Priority must be one of -1, 0, 1.
- Patterns must parse.
- Instance-scope subscribers are allowed only for `CoreModule`.
- A module's `RecurringJob` must be `per_household`; only `CoreModule` declares instance schedules, because instance jobs are core-only.
- A client-visible `EventType` carries a `read_permission`; a server-only one carries none.
- Every module that uses `ctx.jobs()` or `ctx.events()` must declare the `jobs` or `events` capability (R50).

```rust
// stube-sdk::jobs
#[non_exhaustive] pub struct JobKind { pub kind: String, pub queue: String, pub priority: i8,
    pub lease: Duration, pub max_attempts: u32, pub handler: Arc<dyn JobHandler> }       // Contribution
#[non_exhaustive] pub struct RecurringJob { pub name: String, pub kind: String, pub payload: String,
    pub cron: String, pub timezone: String, pub per_household: bool }                     // Contribution
#[non_exhaustive] pub struct EnqueueRequest { pub kind: String, pub payload: String /* JSON */,
    pub run_at: Option<Timestamp>, pub dedup_key: Option<String>, pub max_attempts: Option<u32> }
#[non_exhaustive] pub struct ScheduleRequest { pub name: String, pub kind: String, pub payload: String,
    pub cron: String, pub timezone: String }

pub trait Jobs: Send + Sync {
    fn enqueue<'a>(&'a self, tx: &'a mut HouseholdTx, req: EnqueueRequest) -> BoxFuture<'a, Result<JobId, JobError>>;
    fn cancel<'a>(&'a self, tx: &'a mut HouseholdTx, id: JobId) -> BoxFuture<'a, Result<(), JobError>>;
    fn upsert_schedule<'a>(&'a self, tx: &'a mut HouseholdTx, req: ScheduleRequest) -> BoxFuture<'a, Result<ScheduleId, JobError>>;
    fn delete_schedule<'a>(&'a self, tx: &'a mut HouseholdTx, name: &'a str) -> BoxFuture<'a, Result<(), JobError>>;
}
pub enum JobOutcome { Done, Retry { after: Option<Duration>, code: ErrorCode }, Permanent { code: ErrorCode } }
pub trait JobHandler: Send + Sync {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome>;
}
// typed sugar outside the WIT surface
pub trait JobPayload: Serialize + DeserializeOwned + Send + 'static { const KIND: &'static str; }
pub fn typed_handler<P: JobPayload, F>(f: F) -> Arc<dyn JobHandler>;   // bad JSON → Permanent(payload-invalid)
```

`ErrorCode` is a validated `[a-z][a-z0-9-]{0,63}` slug. `ErrorCode::NOT_SETTLED` (`not-settled`) has a meaning to the backfill job (D12): read the page again later, without using an attempt. Free-text errors go to logs and traces only (D6). Priority is a property of the `JobKind`, not of each enqueue, so a caller cannot raise it per request. `JobCtx` exposes:

- `job_id()`, `household()`, `attempt()`;
- `cancelled()`, a future that resolves on a cancel request, lease loss or shutdown;
- `scope() -> TxScope`, minted by the host from the claimed job, used with `ctx.begin(&scope)`;
- `complete_in(&mut HouseholdTx)`, which marks success inside the handler's final transaction, fenced by the claim token (D5).

Handlers never receive an open transaction, because ML jobs run for minutes. Instance jobs and `InstanceJobs::enqueue_instance(&mut InstanceTx, …)` exist only in `stube-jobs`.

```rust
// stube-sdk::events
#[non_exhaustive] pub struct EventType { pub type_: String, pub client_visible: bool,
    pub read_permission: Option<String> }                                              // Contribution
#[non_exhaustive] pub struct EventSubscriber { pub name: String, pub patterns: Vec<String>,
    pub scope: SubscriberScope /* Household | Instance (CoreModule only) */,
    pub backfill: bool /* R67: requires a SnapshotSource for each matched type */,
    pub handler: Arc<dyn EventHandler> }                                               // Contribution
#[non_exhaustive] pub struct NewEvent { pub type_: String, pub subject: GlobalId, pub data: String,
    pub subject_version: Option<i64>, pub collection: Option<String>, pub collection_state: Option<String> }
pub trait Events: Send + Sync {
    fn publish<'a>(&'a self, tx: &'a mut HouseholdTx, ev: NewEvent) -> BoxFuture<'a, Result<EventId, EventError>>;
    /// R68: true when every lane of every subscriber matching the event's type has passed it
    fn lanes_passed<'a>(&'a self, scope: &'a TxScope, event_id: EventId) -> BoxFuture<'a, Result<bool, EventError>>;
}
pub trait EventHandler: Send + Sync {
    fn handle<'a>(&'a self, tx: &'a mut DeliveryTx, ev: &'a EventEnvelope) -> BoxFuture<'a, Result<(), ErrorCode>>;
}
// DeliveryTx = HouseholdTx for Household subscribers; InstanceTx (stube-jobs internal) for Instance ones
```

`ModuleCtx::jobs()` and `ModuleCtx::events()` are bound to the calling module, which is how `publish` enforces the type prefix. They return an error if the capability is undeclared (R50).

WIT mapping (package version = `MODULE_CONTRACT_VERSION`):

```wit
interface jobs {
  use types.{household-tx, timestamp, job-id, error-code};
  record enqueue-request { kind: string, payload: string, run-at: option<timestamp>,
                           dedup-key: option<string>, max-attempts: option<u32> }
  variant job-outcome { done, retry(tuple<option<u64>, error-code>), permanent(error-code) }
  enqueue: func(tx: borrow<household-tx>, req: enqueue-request) -> result<job-id, job-error>;
  cancel: func(tx: borrow<household-tx>, id: job-id) -> result<_, job-error>;
}
interface job-handler { run: func(ctx: borrow<job-ctx>, kind: string, payload: string) -> job-outcome; }
interface events {
  record new-event { %type: string, subject: string, data: string, subject-version: option<s64>,
                     collection: option<string>, collection-state: option<string> }
  publish: func(tx: borrow<household-tx>, ev: new-event) -> result<string, event-error>;
}
interface event-handler { handle: func(tx: borrow<household-tx>, subscriber: string, ev: event-envelope) -> result<_, error-code>; }
```

Contribution records (`job-kind`, `recurring-job`, `event-type`, `event-subscriber`) are plain WIT records. Handler objects become exported functions dispatched by `kind` or subscriber name. Instance-scope subscribers have no WIT form because they are core-only.

### D3. Enqueue

1. Validate that the kind is registered. The registry is built at startup from every compiled-in module, so worker and server agree. The household comes from the `HouseholdTx`. If the kind's module is disabled for that household (`core.household_modules`, R51), enqueue fails with `module-disabled`. If the household is soft-deleted (`core.households.deleted_at` set), enqueue fails with `household-deleted` (D9).
2. Run `INSERT … ON CONFLICT (household_id, kind, dedup_key) WHERE dedup_key IS NOT NULL AND state IN ('scheduled','pending') DO NOTHING RETURNING id`. If no row comes back, select the existing id. A dedup no-op changes nothing, so it cannot shift the household's place in the fair order.
3. Every job is inserted as `scheduled` with `run_at` = the requested time or `now()`, and gets its `vstart` (D4) at promotion. A `HouseholdTx` cannot see other households' pending jobs, so it cannot compute the queue-wide `head`; promotion runs in an `InstanceTx` that can, and claim loops promote before they claim, so a job due now is claimable at once.
4. A job whose kind is unknown, whose kind belongs to another module, whose payload is not JSON or whose `max_attempts` is 0 is refused, and nothing is written.
5. `pg_notify('core_jobs', queue)` runs in the same transaction.

Dedup matches only `scheduled` and `pending` jobs. A re-enqueue while a job is `running` creates a second job, so an edit made mid-run is not lost.

A transaction whose enqueue was a no-op may still be open when a worker claims the job. The handler would then miss that transaction's change, and no other job would follow. So the worker, after the claim and before the handler, waits for the key's lock (`lock_retry_dedup`), which every keyed enqueue holds until its transaction ends, and releases it at once. Whoever holds the lock then either saw the job as pending, and the worker waits for them, or took it after the claim, found the job `running` and inserted a new one. The waiting job keeps its lease and its permit and can be cancelled. While it waits the worker holds no job row, so nothing can deadlock with it. After a statement timeout it asks again.

Locking the existing row in the enqueue (`FOR SHARE`) would also keep the job back, because claims skip locked rows. It was rejected: when requests for one key overlap, the row is always locked and the job never runs, and a cancel would wait for the requesting transaction.

### D4. Fairness: start-time fair queuing without a clock table

A bucket is `(queue, household, priority)`. A new pending job gets

```
head   = min(vstart) over pending jobs in queue      -- index jobs_claim prefix (queue, vstart)
tail   = max(vstart) over pending jobs in bucket     -- index jobs_bucket
vstart = tail IS NULL ? head : greatest(tail + 1, head)
```

The claim orders by `vstart, priority DESC, id`. Both lookups are single index probes, so promotion cost is O(log n) per bucket and a 100k import is not quadratic. The tail lookup orders by `vstart DESC NULLS LAST`, which only `jobs_bucket` provides: a backward scan of `jobs_claim` would otherwise match the order, and with one household's backlog in the statistics the planner picks it and walks the whole queue for an idle household. Promotion holds `pg_try_advisory_xact_lock` on one key, so concurrent promoters never hand out the same `vstart` twice; a process that does not get the lock skips that round.

- **Backlog:** a household with a backlog has `tail` far ahead of `head`.
- **Idle household:** a household with nothing pending lands at `head`, so its job is claimed after at most one job per other household tied there.
- **Bursts:** two simultaneous bursts interleave 1:1.
- **Cancellation:** cancelling or purging a backlog removes its pending rows, so the household's next job starts at `head` again. There is no stored clock to penalise it.
- **Retries:** a retry re-enters through promotion with a fresh `vstart` and does not jump the line.
- **Priority:** priority is per kind (-1, 0, 1) and forms its own bucket. A high-priority job of household A starts at `head` and wins ties, so it overtakes A's own backlog. Spamming high-priority work only gives A one extra fair stream, at most 3× its share, never more.

Alternatives rejected:

- `DISTINCT ON (household_id)` round-robin at claim time scans every pending row on every claim.
- A stored per-household clock is penalised by dedup no-ops and cancelled backlogs, and needs repair logic.
- Global priority lets any user-triggerable high-priority path starve other households.

### D5. Claim, run, heartbeat, complete

Each process runs one claim loop per queue it serves, with `concurrency` permits, configured as `[jobs.queues.<q>] concurrency = 4, run_in = "serve" | "worker"`. A loop waits for a free permit and a wakeup: `LISTEN core_jobs`, or a 1 s poll. Then, in `InstanceTx`:

```sql
WITH c AS MATERIALIZED (  -- runs once; inside `WHERE id IN (…)` it may run per row and overshoot LIMIT
  SELECT c.id FROM core.jobs c
  WHERE c.state='pending' AND c.queue=$q AND c.kind = ANY($known_kinds)
    AND (c.household_id IS NULL OR coalesce((SELECT m.enabled FROM core.household_modules m
         WHERE m.household_id=c.household_id AND m.module_id=c.module),
         c.module <> ALL($default_off_modules)))  -- no choice: the module's default_enabled
    AND (c.household_id IS NULL OR NOT EXISTS (SELECT 1 FROM core.households h
         WHERE h.id=c.household_id AND h.deleted_at IS NOT NULL))  -- D9
  ORDER BY c.vstart, c.priority DESC, c.id
  LIMIT $free_permits FOR UPDATE SKIP LOCKED)
UPDATE core.jobs j SET state='running', attempt=attempt+1, claim_token=gen_random_uuid(),
       lease_expires_at = now() + make_interval(secs => $lease_of_kind), updated_at = now()
FROM c WHERE j.id = c.id
RETURNING id, household_id, kind, payload, attempt, max_attempts, claim_token;
```

Jobs of a module disabled for a household are skipped and stay `pending` (R51). They run again once the module is re-enabled, or a module purge deletes them (D9).

**Fencing.** Every later write is fenced on `(id, claim_token)`. A reclaim mints a new token, so a stale attempt can never complete or fail a job that another claim owns, even inside the same process.

- **Heartbeat**, every `lease/3`: `UPDATE … SET lease_expires_at = now()+lease WHERE id=$1 AND claim_token=$t AND state='running' RETURNING cancel_requested`. Zero rows means the lease is lost: fire `cancelled()` and drop the outcome.
- **`complete_in(tx)`**, inside the handler's household transaction (`core.jobs` is tenant-visible): `UPDATE core.jobs SET state='succeeded', finished_at=now() WHERE id=$1 AND claim_token=$t AND state='running'`. If the row count is not 1, the call returns `LeaseLost` and the handler's transaction must roll back.

Outcomes:

- `Done`: `succeeded`, unless `complete_in` already did it.
- `Retry`, a handler panic (`panicked`) or a lease loss reaped later (`lease-expired`): if `attempt >= max_attempts`, the job goes `dead`. For a household job, that transition and the `dev.stube.core.job.dead-lettered` publish run together in a host-minted `HouseholdTx` (`TxScope::for_job`), because `publish` needs the household's transaction and `core.events` grants no instance-scope INSERT. Instance jobs go `dead` in an `InstanceTx` and publish nothing. Otherwise it goes `scheduled` with `run_at = now() + delay`, where `delay = after.unwrap_or(min(1h, 10s·2^(attempt−1))) · U(0.5, 1.0)`.
- `Permanent`: `dead`.
- `cancel_requested` is set and the outcome is not `Done`: `cancelled`, with `error_code = 'cancelled'`. A `Done` that raced the cancel stays `succeeded`.

Maintenance loop, every process, every 1 s, each step in its own `InstanceTx` in batches of 500:

- **Move:** at the start and every 15 s, `scheduled` and `pending` jobs whose kind now runs on another queue go to that queue as `scheduled`. A claim loop only claims the kinds of its queue, so a job from an older server would otherwise wait for ever, and its key would swallow later enqueues.
- **Promote:** `scheduled` jobs with `run_at <= now()` become `pending` with a D4 `vstart`.
- **Reap:** select up to 500 `running` jobs (index `jobs_running`) with `lease_expires_at < now() - 5s` in an `InstanceTx`, reading only `(id, household_id, claim_token)`. Each job then takes the failure path with `lease-expired` in its own transaction: a `HouseholdTx` for household jobs, so a dead-letter publish is possible, or an `InstanceTx` for instance jobs, fenced on the claim token it read. A failure on one job is logged and counted (`stube_job_reap_errors_total`) and does not roll back the others.
- **Schedules:** `… FROM core.job_schedules WHERE enabled AND next_run_at <= now() FOR UPDATE SKIP LOCKED`. Enqueue with `dedup_key = 'schedule:<id>:<next_run_at>'`. A `per_household` schedule fans out over active households where the module is enabled. Then set `next_run_at` to the first occurrence after `now()`, which coalesces missed runs. Cron and DST use `croner` + `jiff` (with its bundled tz database).
- **Module purge and the enabled check.** Enqueuing reads the household's choice first and takes the module's lock only when the module is on, then reads again. A purge holds that lock while it deletes, so a scheduler round never waits for one. One window is left: a round reads "on", then the owner turns the module off and the purge takes the lock before the round does. A household's own schedule of that module can then deadlock the round with the purge; PostgreSQL aborts one of them and it is retried.
- **Prune** (instance job `core.prune`, hourly, priority -1): delete succeeded and cancelled jobs after 7 days and dead jobs after 30 days. Each transaction deletes at most 1,000 rows, to keep transactions short (D7 horizon). A run does at most 100 of them, oldest jobs first, and leaves the rest to the next hour, so the first run on a server with a long backlog does not hold a place in the queue for long.

**Shutdown.** On SIGTERM: stop the claim loops, fire `cancelled()` on all running handlers, and wait `[jobs] shutdown_grace` (30 s) while heartbeats continue. Then `UPDATE … SET state='pending', attempt=attempt-1, claim_token=NULL WHERE claim_token = ANY($mine) AND state='running'`.

**`stube worker --queues ml,media [--concurrency N]`** builds the same registry, runs claim loops for those queues only, and serves the admin listener (`/metrics`, `/healthz`) but no public API. It never runs the sequencer, the dispatcher or the SSE hub. The server skips queues configured `run_in = "worker"`. Three queues belong to the server: `core-events` (snapshot backfill), `core-uploads` (upload expiry) and `core-modules` (fetching modules, change `module-installation`). Configuring any of them for a worker is a startup error in both processes. Job handlers may raise `statement_timeout` per transaction. They must not hold one transaction open for the whole job.

### D6. Job admin API

| Endpoint                                                                                                     | Who                                                                                         | Fields                                                                                                           |
| ------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `GET /api/v1/jobs?state&queue&kind&cursor`                                                                   | `core/household#manage`, scope `core:admin`                                                 | id, kind, queue, state, priority, attempt, max_attempts, run_at, created_at, updated_at, finished_at, error_code |
| `GET /api/v1/jobs/{id}`, `POST …/{id}/retry`, `POST …/{id}/cancel`                                           | same                                                                                        | same                                                                                                             |
| `GET /api/v1/admin/jobs?household&state&queue&kind&cursor`, `POST /api/v1/admin/jobs/{id}/retry`, `…/cancel` | instance admin, scope `instance:admin` (R34); mutations need step-up (`auth_time` ≤ 10 min) | as above plus `household_id`                                                                                     |

Instance job retry and cancel are POST mutations with replay semantics. Their idempotency records live in the dedicated `core.instance_idempotency_keys` table, whose required nil household UUID is enforced by a check constraint and instance-scope RLS. Household replay records remain in `core.idempotency_keys`, so an instance transaction cannot update them. Other instance-admin GET, PUT and DELETE routes retain their existing no-replay behavior.

- **Kinds shown to the household** (module contract 1.47). `JobKind::household_visible()` marks a kind that a person starts as such, and the household routes read, list, retry and cancel only those; the filter is part of the query, so pages and cursors count visible jobs only. A kind that says nothing stays hidden, so a new kind of a module is private until its author decides otherwise. Visible today: `music.rescan`, `files.mount-detach`, `core.module-purge` and `core.search-run`. Copies and scans of a server folder answer with a job ID that these routes do not find; their state is on the folder. The instance routes cover every kind.
- **Payloads** are never returned: they may name objects, such as a private file, that an admin cannot read.
- **Error text** is never stored. `error_code` is a slug the handler chose, such as `payload-invalid`, `exif-unreadable` or `lease-expired`. Free text, which may contain file names, goes only to logs and traces, joined by `job.id`. That makes `error_code` safe to show to household and instance admins alike.
- **Household access** goes through `Authz::check(principal, "manage", core/household:<hh>)`. A denied list returns 403 `forbidden`, because the endpoint is not secret. A denied single job returns 404 `not-found`. A token without a household, such as an instance-admin token (R20), gets 403 `household-required`.
- **Cursors** are AEAD-sealed through the gateway helper and bound to principal, household, endpoint and filter (R30).
- **Household job history indexes** match the list query's household filter and descending id order, with a second index for state-filtered pages. The query adds only active filters so PostgreSQL can use each index. Migration `0006_jobs_admin_listing.sql` replaces the unused `(household_id, state, created_at DESC)` index; indexes increase write cost but keep page reads bounded by the matching household rows.
- **Retry** is allowed from `dead` or `cancelled`. The job returns to `scheduled` with `run_at = now()`, `attempt = 0` and the `error_code` cleared; promotion moves it to `pending` with a fair `vstart` without bypassing tenant RLS.
- **Retry deduplication conflict** is scoped to the same household, kind and key. Retrying a dead or cancelled job returns 409 `conflict` without changing it when any other job with that key is scheduled or pending, or a newer job is running. When a newer running job returns `Retry`, it cancels older scheduled or pending duplicates as `superseded` and requests cancellation of older running duplicates before it schedules. This closes the race where an older running job might otherwise schedule after the duplicate cleanup and collide on `jobs_dedup`; its next non-success outcome becomes cancelled, preserving the newer job's payload.
- **Cancel:** from `scheduled` or `pending` the job goes directly to `cancelled`. From `running`, `cancel_requested` is set and D5 decides the end state. Any other transition returns 409 `conflict`.
- **Route metadata:** `RouteMeta { idempotency: Replay, extra_scopes: [core:admin] }` for household routes, and `extra_scopes: [instance:admin]` for instance routes.

MCP tools `core_list_jobs`, `core_get_job`, `core_retry_job` (`idempotentHint: true`) and `core_cancel_job` (`destructiveHint: true`; confirmation and `idempotency_key` required, R43) are `ToolSpec` contributions with `extra_scopes: [core:admin]` (R42). They call the same service functions, and each has a `ParityCase` against its REST route. The instance-admin endpoints are REST-only: they are the operator surface, `instance:admin` is never granted to MCP clients, and they get an explicit parity exemption.

### D7. Event publish, sequencing and dispatch

**Publish** runs in the producer's `HouseholdTx`:

1. Validate: the type prefix is the calling module, the type is declared, and the subject parses.
2. Build the envelope. If `subject_version` is set, it goes in the CloudEvents extension `subjectversion`.
3. Insert into `core.events`.
4. `SELECT pg_notify('core_events', '')`. Postgres delivers NOTIFY only on commit.

**Sequencer.** `seq` is allocated at insert time, so reading by `seq` can skip a row that commits later. The sequencer instead assigns positions in **transaction-id order**. It only takes rows whose `txid` is below the oldest still-running transaction id, so no lower-ordered row can appear afterwards. Leadership is a transaction-scoped advisory lock taken inside every sequencing transaction. If a connection drops, its lock and its uncommitted positions vanish together, so two leaders can never interleave commits.

```sql
BEGIN;  -- InstanceTx
SELECT pg_try_advisory_xact_lock(hashtext('stube.events.sequencer'));  -- false → ROLLBACK, not leader this round
WITH ready AS (
  SELECT id FROM core.events
  WHERE position IS NULL AND txid < pg_snapshot_xmin(pg_current_snapshot())
  ORDER BY txid, seq LIMIT 1000 FOR UPDATE)
-- positions assigned in a loop over `ready` in (txid, seq) order, nextval each
UPDATE core.events SET position = nextval('core.event_position'),
       household_position = $household_next WHERE id = $each;
-- one upsert per household in the batch: head = its last household_position
INSERT INTO core.event_household_heads (household_id, head) VALUES ($h, $head)
  ON CONFLICT (household_id) DO UPDATE SET head = EXCLUDED.head;
SELECT pg_notify('core_events_sequenced', $max_position::text);
COMMIT;
```

`household_position` is `head + 1, head + 2, …` for that household's rows in the batch, read from `core.event_household_heads` under the same advisory lock, so it is dense and gap-free per household and only the leader writes it. `position` stays the instance-wide order for lanes, routing and retention; it never leaves the server.

**Guarantees.** Positions strictly increase and are final once visible: no consumer ever sees position p and later finds a smaller one. Sequence gaps are possible after a rolled-back sequencing transaction, so consumers read "next existing position", never "position + 1".

The order is xid order, not commit order, and causal order across concurrent transactions is not guaranteed. Example: a transaction with an older xid reads a row that a newer xid committed, then publishes. Its event can be positioned before the event it reacted to.

Where per-object order matters, producers set `subject_version`, the object's row version incremented under its row lock. Subscribers and clients ignore an event whose `subjectversion` is not greater than the last one they applied for that subject. `StateChange` is unaffected: it is only a hint, and the client always syncs from its own stored state through `/changes`, whose counter is commit-ordered (R31).

**Delivery lanes.** One cursor per subscriber would let a single household's poison event stall delivery for every household. Each subscriber instead has a lane per household. All loops below run in server processes only.

```
startup / every 60 s (InstanceTx): upsert core.event_subscriptions for each declared subscriber;
    new row: scanned = current max(position) (start at head); refresh last_seen_at

router loop, per subscriber, on NOTIFY core_events_sequenced | 1 s tick (InstanceTx, ≤ 1,000 events):
    batch = events with position > scanned, type matching patterns
    for each household h in batch:
        INSERT INTO core.event_lanes (subscriber, h, position = <first matching position in h> - 1, target = <max>)
        ON CONFLICT DO UPDATE SET target = greatest(target, excluded.target)
    scanned = max position in the batch (or the last scanned position if nothing matched)

lane loop, per subscriber, up to [jobs.events] lane_concurrency (default 4) lanes at once:
    claim (InstanceTx): UPDATE core.event_lanes SET claim_token = gen_random_uuid(),
                        lease_expires_at = now() + 60s
                        WHERE (subscriber, household_id) IN (SELECT … WHERE position < target
                              AND next_attempt_at <= now() AND (lease_expires_at IS NULL OR lease_expires_at < now())
                              ORDER BY next_attempt_at LIMIT n FOR UPDATE SKIP LOCKED) RETURNING …
    for each claimed lane, repeat until position = target or lease lost:
        scope = TxScope::for_event(h)                -- host-minted
        tx = begin(&scope)                           -- HouseholdTx (InstanceTx for Instance subscribers)
        ev = next event in h with position > lane.position matching patterns   (RLS-visible)
        if the subscriber's module is disabled for h and ev is not dev.stube.core.*: skip handler (R51)
        else handler.handle(tx, ev)
        UPDATE core.event_lanes SET position = ev.position, attempt = 0, first_failed_at = NULL,
               error_code = NULL, lease_expires_at = now() + 60s
        WHERE subscriber = $s AND household_id = h AND claim_token = $t AND position = $prev
        -- row count ≠ 1 → ROLLBACK (lease lost or concurrent advance); handler writes roll back with it
        COMMIT
      on handler error: ROLLBACK; in InstanceTx (fenced on claim_token): attempt += 1,
        first_failed_at = coalesce(first_failed_at, now()), error_code = code,
        next_attempt_at = now() + jitter(min(5 min, 1 s·2^attempt)), release lease;
        if Household subscriber and (attempt >= 8 or now() - first_failed_at > 10 min):
           one InstanceTx: insert dead job core.event-redeliver {subscriber, event_id} in h,
           position = ev.position, attempt = 0 (fenced), release lease
        Instance subscriber: never dead-letters (R69); backoff jitter(min(15 min, 1 s·2^attempt)),
           stube_event_lanes_stuck{subscriber} = 1 once now() - first_failed_at > 1 h (alert)
```

The cursor advance runs **in the handler's own transaction**. `core.event_lanes` is tenant-isolated, so a `HouseholdTx` for household h can update h's lane row. The `claim_token` and `position = $prev` guard make a lost lease or a concurrent runner roll the whole transaction back. Each advance also renews the lease, so a long backlog never loses its lease midway.

**Delivery guarantees.**

- Delivery is at least once.
- Household-database writes commit exactly once together with the cursor; only external side effects can repeat. Handlers deduplicate those by event `id`.
- Order is preserved per (subscriber, household).
- A poison event in one household stalls only that household's lane, and for at most 10 min.
- Instance-scope subscribers (purges) use the same lanes with an `InstanceTx`, which also sees `core.event_lanes`. They never dead-letter, because a skipped purge would leave household data behind (R69). They retry with backoff capped at 15 min, and `stube_event_lanes_stuck` raises an alert after 1 h. A delivery must stay short: it must not hold the `DeliveryTx` for bulk work. Any long work, such as deleting many rows or blobs, is handed off in the delivery transaction to an instance job deduplicated per household (`dedup_key = '<subscriber>:<household>'`), whose handler works in batches.

**`core.event-redeliver`** is a core job kind. Its handler loads the event (`event-pruned` → permanent failure) and calls the subscriber in a transaction for the event's household, using the subscriber's scope.

**`lanes_passed(scope, event_id)`** (R68) runs in an `InstanceTx` internally. A household `TxScope` may ask only about events of its own household; otherwise the answer is `NotFound`, the same as for an unknown id, so other households' ids cannot be probed. An instance `TxScope` (core crates) may ask about any event. It returns `true` when, for every subscriber whose patterns match the event's type and whose `last_seen_at` is within the last day:

- `scanned ≥ position`; and
- the subscriber's lane for the event's household, if one exists, has `position ≥ event.position` and no backfill running.

Identity's hard delete of a household waits on this, with its 30-day floor. Retention uses the same predicate.

**Retention** (instance recurring job `core.events.prune`, hourly, batches of 1,000 rows per transaction). An event at position p of household h may be deleted only when both conditions hold:

1. It is older than `[jobs.events] retention` (7 d), or older than `max_retention` (30 d) when cursors still lag.
2. Every subscriber whose `last_seen_at` is within the last day has `scanned ≥ p`, and its lane for h, if one exists, has `position ≥ p`.

The `max_retention` override never applies to `dev.stube.core.household.deleted` or `dev.stube.core.module.purged` events: those are kept until every active subscriber's lane has passed them (R40). Each event dropped from a lagging lane increments `stube_events_dropped_total{subscriber}`. Lanes with `position = target` and no activity for `retention` are deleted.

### D8. SSE hub and wire format

Each server process has one hub task. On `core_events_sequenced`, or on a 1 s tick, it reads `position > hub_head` in batches through an `InstanceTx` and fans each event out to that household's connections through bounded per-connection channels of 1,024 messages. Per connection:

1. **Authenticate** through the gateway. `Link` principals get 403 `forbidden` (R36), and so do principals without a household (`household-required`). Scopes determine the visible modules (`<module>:read`), minus modules disabled for the household (R51).
2. **Limits:** 4 streams per (account, client) and `[jobs.sse] max_connections` (2,000) per instance. Over the limit: 429 `rate-limited` with `Retry-After: 10`.
3. **Re-validation** every 60 s, immediately on `dev.stube.core.membership.removed` for this account and household, and on `dev.stube.core.token.revoked` whose `sid` matches the stream's token (R64). It checks the membership, the revoked `sid` and the token `exp`. A failure sends `reauth` and closes the stream.
4. **`types`:** comma-separated patterns using the D7 syntax. Only types declared `client_visible` with a `read_permission` can match.
5. **Resume.** SSE ids are **household positions** (`core.events.household_position`), never the instance-wide `position`, so no value a client sees moves when another household commits. The head is the household's database head, `SELECT head FROM core.event_household_heads WHERE household_id = $h` (0 when absent) in a `HouseholdTx`, not the process's `hub_head`. Send `reset` and start live when `Last-Event-ID` is any of:
   - unparseable;
   - lower than the household's oldest retained household position;
   - greater than the household head;
   - more than 10,000 behind the household head (`head − id`, exact because household positions are dense).

   Otherwise subscribe to the hub first, replay `SELECT … WHERE household_id = $h AND household_position > $id ORDER BY household_position` in a `HouseholdTx` up to the household head, then switch to live and drop live messages with household position ≤ last replayed. If the hub lags behind the database head, replay continues until the hub catches up. A lagging process therefore never causes a spurious `reset`.

6. **Filter.** `state` path: if the event has `collection` and its module is visible, record `changed[household][collection] = coll_state` in a 250 ms window. `cloudevent` path: the type matches the requested patterns, then `Authz::check(principal, read_permission, subject)`. Checks are deduplicated per subject within a hub batch. Freshness after revocation comes from authorization's revision-keyed cache.
7. **Heartbeat** comment every 25 s.

Wire format:

```
retry: 5000

event: state
id: 4713
data: {"@type":"StateChange","changed":{"0190a…(household id)":{"files/file":"s:812","files/folder":"s:90"}}}

event: cloudevent
id: 4714
data: {"specversion":"1.0","id":"0190d0e2-…","type":"dev.stube.files.file.renamed","source":"/households/0190…/files","subject":"stube:files:file:0190…","household":"0190…","subjectversion":7,"time":"2026-12-05T10:00:00Z","datacontenttype":"application/json","data":{…}}

: hb

event: reset
id: 9120
data: {"@type":"Reset","reason":"too-far-behind"}

event: reauth
data: {"@type":"Reauth"}
```

- `StateChange` follows RFC 8620 §7.1: `changed` is keyed by account id, which is the household id in Stube, and then by type.
- Every SSE `id` is a household position: `state.id` is the highest household position coalesced into it, and a `cloudevent` carries its event's household position. The hub still reads by instance `position` internally.
- `reset` carries `id: <household head>`. EventSource keeps the last event ID when an event has no `id` field, so an id-less reset would make the browser resend the pruned id and loop. Reset reasons: `too-far-behind`, `invalid-id`, `slow-consumer`.
- Deletion events usually fail the subject check, because their tuples are removed in the same transaction. Clients learn of deletions through `StateChange` → `/changes` (`destroyed`).
- `StateChange` checks only the module scope. It reveals that a household collection changed, never which object or what changed, and it costs no authz calls.

**Discovery** (R41): `/.well-known/stube` gains `"events": {"href": "/api/v1/events", "formats": ["state", "cloudevent"], "retention_seconds": 604800, "heartbeat_seconds": 25}`.

### D9. Events this change emits and consumes

**Emits** `dev.stube.core.job.dead-lettered`: subject `stube:core:job:<uuid>`, data `{kind, queue, attempt, error_code}`, admin-only and never sent on client SSE (R64). Declared through `CoreModule`.

**Consumes** two events through `CoreModule` subscribers in **instance scope** (R40):

- **`dev.stube.core.household.deleted`**, subscriber `core.jobs-household-purge`. In its delivery transaction it closes H's SSE streams with `reauth` and enqueues the instance job `core.jobs-household-purge` (dedup key `household:<H>`). That job, in batches of 1,000:
  - cancels H's `scheduled` and `pending` household jobs (instance jobs are never touched, so other crates' purge jobs are safe);
  - sets `cancel_requested` on H's `running` household jobs, so their next heartbeat fires `cancelled()` and D5 ends them `cancelled` (a `Retry` outcome no longer requeues them);
  - deletes H's schedules;
  - deletes H's finished jobs.

  It then checks quiescence: if H still has a `scheduled`, `pending` or `running` household job, the purge job returns `Retry` (backoff 5 s, capped at 60 s, never dead-lettered, like instance lanes) and repeats the whole pass. It finishes only when H has none. A handler that already passed its cancel check and returns `Done` commits that last transaction; the next pass deletes its finished row.

  Nothing new can start for H meanwhile. Enqueue (D3) and promotion fail closed once `core.households.deleted_at` is set, and the claim query (D5) skips H's household jobs, so a follow-up enqueued by a handler that read the household before the delete committed is caught by the next quiescence pass. Instance jobs (`household_id NULL`), including every crate's purge jobs for H, are unaffected.

  H's events are **not** deleted: they age out through D7 retention, which keeps `household.deleted` until every subscriber has passed it. `core.events` has no FK to `core.households`, so the household row's hard delete does not cascade into the log.

- **Module purge** (R51). M's jobs and schedules in H go **before** its data does, while M is off: the purge calls `stube_jobs::module_purge::remove_module_jobs` under M's lock (`HouseholdModulesStore::lock`). It deletes M's jobs, finished ones included, and schedules, sets `cancel_requested` on running jobs and returns their kinds; the purge deletes nothing else until none is left. It first locks all of M's job rows in H, so a claim or a finish in flight is waited for and no job changes state before the call returns. It locks them newest first, because a retrying finish holds its own row and then updates older ones with its dedup key. A handler calls `complete_in` last: an enqueue for M after it would wait for M's lock while the purge waits for the job's row, and PostgreSQL would abort one of the two. A job that ignores cancellation keeps the purge pending, which the purge logs. Nothing new appears meanwhile: M cannot be turned on while its purge is pending, and every enqueue and schedule firing for a module that is off fails with `ModuleDisabled`. Lane delivery and backfill pages take M's lock shared before running M's subscriber while M is on, so their writes cannot land behind the purge. Subscriber `core.jobs-module-purge`, on `dev.stube.core.module.purged`, moves the lanes of M's subscribers in H (matched by the `<M>.` prefix) up to just before the purge event instead of deleting them, because a lane also holds later events.

`dev.stube.core.module.disabled` needs no handler here, and `module.enabled` needs one only for backfill subscribers (D12). Pending jobs resume on their own once the claim filter sees the module enabled. The lane loop always passes `dev.stube.core.*` events through, so a module's own subscriber receives `module.enabled` for its household and reconciles the events it skipped while disabled.

Core job kinds: `core.event-redeliver`, `core.event-backfill`, `core.jobs-household-purge`, `core.events.prune`, `core.prune`. Household export (R56) runs as a job of the exporting crate. This change only provides the queue.

### D10. Observability

Metrics:

- `stube_jobs{queue,state}`, a gauge sampled every 15 s;
- `stube_job_runs_total{kind,outcome}`;
- `stube_job_claim_latency_seconds{queue}`;
- `stube_events_sequencer_lag_seconds`, the age of the oldest unsequenced event, with an alert at 30 s;
- `stube_event_lane_lag{subscriber}`, the maximum over lanes of `target − position`;
- `stube_event_lanes_failing{subscriber}`;
- `stube_event_lanes_stuck{subscriber}`, set for instance-scope lanes failing for more than 1 h (alert);
- `stube_job_reap_errors_total`;
- `stube_events_dropped_total`;
- `stube_sse_connections`.

Every job run and every delivery is a span carrying `job.id` / `event.id`, linked to the enqueuing request through the CloudEvents `traceparent` extension, which is also stored in the job payload metadata. Handler error text is logged on that span.

### D11. Configuration (`[jobs]`, R45)

`shutdown_grace`, `queues.<q>.{concurrency, run_in}`, `events.{retention, max_retention, lane_concurrency}`, `sse.{max_connections, per_client}`. Unknown keys fail startup.

### D12. Snapshot backfill (R67)

A subscriber that declares `backfill: true` (validated at startup: every type its patterns match must have a `SnapshotSource` contribution, which core-foundation defines) gets current state before live events in three cases:

1. **Lane creation.** At registration, lanes are created eagerly for every active household with the module enabled. The router creates further lanes when a new household produces its first matching event.
2. **Module re-enabled.** `dev.stube.core.module.enabled` arrives for the subscriber's module and household.
3. **Subscriber data purged.** `dev.stube.core.module.purged` arrives for the subscriber's own module and household while the module stays enabled.

`core.event_lanes` gains `backfill_state text NOT NULL DEFAULT 'none' CHECK (backfill_state IN ('none','pending','running'))`, `backfill_from bigint`, `backfill_cursor text` and `backfill_generation bigint NOT NULL DEFAULT 0`.

**Start**, in an `InstanceTx` fenced like any lane write:

- set `backfill_state = 'pending'` and `backfill_from` = the database head;
- set `position = backfill_from` and `target = greatest(target, backfill_from)`;
- clear `backfill_cursor`;
- increment `backfill_generation`;
- enqueue the instance job `core.event-backfill` `{subscriber, household, generation}` with dedup key `backfill:<subscriber>:<household>`. If that deduplicates to a queued job, update its payload to the new generation; if an older job is already running, enqueue a new job for the new generation.

The lane loop skips lanes whose `backfill_state <> 'none'`.

**Job.** For each snapshot source the subscriber matches, in order, the job loops. Each iteration runs in one host-minted `HouseholdTx` for that household. Before reading a page, it locks the lane row and checks that the job payload's generation still matches and the lane remains in backfill. This lock is held through handlers and the cursor update, so a restart either waits for the current page to commit before resetting it or wins first and makes the old job exit without delivering or advancing progress:

1. Read one page (500 records) from the `SnapshotSource` at `backfill_cursor`.
2. Deliver each record to the subscriber's handler as an `EventEnvelope`:
   - type `<original prefix>.snapshot`, e.g. `dev.stube.contacts.contact.snapshot`;
   - `id` = UUIDv5 of (subject, backfill run id);
   - `position = backfill_from`;
   - extension `snapshot: true`.
3. Store the next `backfill_cursor` with `backfill_state = 'running'`.
4. Commit.

A crash resumes from the stored cursor. The dedup key limits duplicate queued jobs; it does not fence an attempt that is already running. The generation check prevents an obsolete attempt from delivering pages, advancing progress, or clearing a newer lane. A handler that cannot read a record yet, because transactions older than its own are still open, answers `ErrorCode::NOT_SETTLED`. The job then rolls the page back, which releases the lane row and the module lock, waits half a second and reads the page again in a new transaction. That is waiting and not a failure, so it uses no attempt; the database's statement and idle-transaction timeouts bound how long an older transaction stays open. Every other handler failure follows job retries (D5); a dead backfill job is visible to admins and retried like any job. When all sources are exhausted, the job sets `backfill_state = 'none'` only if its generation still matches; the lane then resumes live delivery from `backfill_from`.

The server registers the worker on the server-only `core-events` queue because snapshot sources need the module contexts created during server startup. The event router creates missing lanes and starts lifecycle-triggered backfills in the same instance transaction that advances its scan watermark.

**Overlap.** Events committed during the backfill get positions above `backfill_from` and are delivered after the snapshot. A record may appear both in the snapshot and as a following event, which handlers already tolerate (at-least-once). If the module is disabled mid-backfill, the job stops with `module-disabled`; re-enabling starts a fresh backfill.

### Data portability

Nothing lands on disk. Jobs and the event log are operational state in Postgres, not user data. A household export (R56) does not include them, and losing them loses no user data: modules must be able to rebuild derived data, such as thumbnails, by re-enqueueing.

## Risks / Trade-offs

- [`pg_snapshot_xmin` is cluster-wide: any long writing transaction in any database on the cluster stalls sequencing]
  - Stube's own bulk work (prune, purge, promotion) runs in batches of ≤ 1,000 rows per transaction.
  - The pool enforces `statement_timeout = 30s` and `idle_in_transaction_session_timeout = 60s`.
  - Handlers never hold a transaction across a job.
  - `stube_events_sequencer_lag_seconds` alerts at 30 s.
  - The log warns after 60 s, at most every 10 minutes, without naming the other program.
  - The deployment docs recommend a dedicated Postgres cluster, not one shared with other applications.
  - Read-only transactions have no xid and do not hold the horizon.
- [Xid order is not causal order] → stated in the spec; `subjectversion` covers per-object order; `StateChange` relies on commit-ordered `/changes`.
- [A module's `HouseholdTx` can update its own household's `core.event_lanes` and `core.jobs` rows] → modules are trusted first-party crates; the fenced advance detects tampering with `position`; WASM modules (future) get no raw SQL.
- [Lanes add one row per (subscriber, household)] → small (subscribers × households); idle lanes are pruned.
- [SSE `cloudevent` costs one `check` per subject per batch per connection] → default is `StateChange` only; batch dedupe; client-visible types only.
- [NOTIFY is lost while the LISTEN connection reconnects] → the polling fallback and position or state rescans make notifications only a latency optimisation.

## Migration Plan

1. `0001_jobs.sql` creates the job enum, tables and indexes, and calls the RLS helpers. `0002_jobs_finished.sql` adds the prune index. `0003_events.sql` creates the event tables (including `household_position` and `core.event_household_heads`), the sequence and the lanes, and calls the RLS helpers. `0004_event_backfill.sql` adds the snapshot cursor columns. `0005_event_backfill_generation.sql` fences restarted snapshot jobs. `0006_jobs_admin_listing.sql` replaces the household job index with indexes matching the list filters and order. All are forward-only and schema-only (R23).
2. Deploy: migrations run at startup through the core-foundation runner. `stube worker` refuses to start while `core` migrations are behind.
3. Rollback: restore the pre-upgrade database backup and run the previous binary (R23). Jobs queued since the backup are lost, but modules re-derive them; clients receive `reset` and resync through `/changes`. Later schema changes to these tables use expand/contract across two releases.

## Problem types

No new problem types. This change uses core slugs only: `unauthenticated`, `forbidden`, `household-required`, `not-found`, `conflict`, `idempotency-key-reused`, `rate-limited`, `step-up-required`. Job and lane `error_code` values such as `payload-invalid`, `lease-expired`, `panicked`, `cancelled`, `event-pruned`, `not-settled` and `module-disabled` and `household-deleted` are data, not problem types.

## Review findings not adopted

- **`SECURITY DEFINER` advance function for the cursor (blocker 1).** Replaced by per-household lanes in a tenant-isolated table. The handler's `HouseholdTx` advances its own lane under RLS, fenced by claim token and previous position, so no privileged function and no scope switch inside a household transaction is needed. The same change fixes finding 12, where one household could stall a subscriber.
- **"Give Stube its own cluster" (finding 6) as a hard requirement.** It is a documented recommendation plus a lag alert, not a startup check: a home server sharing Postgres must still work, only with higher event latency. Batched deletes and the pool timeouts are adopted.
- **"Apply priority only among one household's jobs" exactly (finding 9).** Priority is a per-kind bucket that competes fairly. A household can gain at most one extra share per priority level (3 levels), which keeps "urgent overtakes own backlog" without a second scheduler.

## Open Questions

None. R64 settled both earlier questions: core-foundation emits `dev.stube.core.module.enabled` and `module.disabled`, and `job.dead-lettered` stays admin-only.
