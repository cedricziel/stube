# Proposal

## Why

Files needs thumbnailing, blob garbage collection and folder-size rollups in the background; Photos needs EXIF extraction, face and embedding ML and album counters; search-and-activity indexes whatever changes. All of them need durable background work and a way to react to each other's changes without calling each other, and the Flutter apps need a push signal so they stop polling `/changes`. Building this once in the core, on the Postgres Stube already requires, avoids each module inventing its own queue and avoids a broker dependency on a home server.

## What Changes

- New core crate `stube-jobs` implementing two new `stube-sdk` traits, `Jobs` and `Events`, reached through `ModuleCtx`.
- **Job queue** in Postgres (schema `core`): enqueue inside the caller's transaction, claim with `FOR UPDATE SKIP LOCKED`, leases with heartbeats and expiry recovery, retries with exponential backoff and jitter, max attempts, a `dead` state, dedup keys, priorities, delayed and cron-recurring jobs, and per-household fair ordering (start-time fair queuing, priority only within a household's share) so one household's backlog cannot starve another's. Jobs of modules a household disabled are skipped.
- Job handlers are declared by modules with a typed payload. They run in the server process by default; queues can be moved to separate worker processes with the new `stube worker --queues <q,…>` subcommand (for ML). Graceful shutdown hands unfinished jobs back without burning an attempt.
- **Event bus**: CloudEvents 1.0 envelope written to a transactional outbox in the producer's transaction; a sequencer assigns gapless positions in commit order; a dispatcher wakes on `LISTEN/NOTIFY` with a polling fallback and delivers at least once, in position order per household, to in-process subscribers declared by modules with type patterns. Each subscriber has a durable cursor per household, advanced in the handler's transaction, so one household's failing event never blocks another; failing deliveries back off and are dead-lettered as a `dead` job that an admin can retry. The log is retained 7 days by default; household-deletion events are kept until every subscriber handled them.
- **Client events**: `GET /api/v1/events` as Server-Sent Events, scoped to the token's household. Clients receive JMAP-style `StateChange` messages per collection by default and may opt in to full CloudEvents, each filtered through `Authz::check` on its subject. `Last-Event-ID` resumes within retention; a `reset` event tells a client that is too far behind to resync with `/changes`. Heartbeats, per-connection limits, principal re-validation every 60 s and on membership removal, no share-link principals, and the stream ends when the access token expires. Discovery advertises the stream.
- **Job administration** for household admins (`core/household#manage`, scope `core:admin`) and instance admins (`instance:admin`, step-up for mutations); payloads are never shown and failures are stored as error codes only.
- This change emits `dev.stube.core.job.dead-lettered` and consumes `dev.stube.core.household.deleted` to purge jobs and schedules and `dev.stube.core.module.purged` to move a purged module's event lanes; the module purge itself removes the module's jobs and schedules (events expire through retention).

Placement: core. Files and Photos both need background jobs and event subscriptions, and `search-and-activity` consumes the event bus; client push is cross-cutting for every module's collections.

REST endpoints added: `GET /api/v1/events` (SSE); `GET /api/v1/jobs`, `GET /api/v1/jobs/{id}`, `POST /api/v1/jobs/{id}/retry`, `POST /api/v1/jobs/{id}/cancel` (household admins); `GET /api/v1/admin/jobs`, `POST /api/v1/admin/jobs/{id}/retry`, `POST /api/v1/admin/jobs/{id}/cancel` (instance admins).

MCP tools added: `core_list_jobs`, `core_get_job`, `core_retry_job`, `core_cancel_job` (household admin scope). No MCP resources. The SSE stream has no MCP counterpart in this change; MCP resource subscriptions belong to `mcp-host`.

Standards: CloudEvents 1.0 (JSON event format, structured mode); W3C/WHATWG Server-Sent Events (HTML Living Standard, `text/event-stream`, `Last-Event-ID`); JMAP (RFC 8620 §7.1) `StateChange` shape for push; RFC 9457 errors; cron expressions in the de-facto Vixie 5-field syntax (no standard covers job queues).

### Non-goals

- Outgoing webhooks and delivery of events to third parties (future change; the outbox and cursors are designed to support it).
- Cross-instance or external brokers (NATS, Kafka, Redis); a broker adapter is not planned.
- Exactly-once side effects outside Postgres; subscribers and handlers must be idempotent.
- WebSocket or JMAP EventSource compatibility endpoints; MCP resource-update notifications.
- Distributed workflow orchestration (job chains, fan-in); modules enqueue follow-up jobs themselves.

## Dependencies

Implementation order position 5. Depends on `core-foundation` (1), `api-gateway` (2), `identity` (3), `authorization` (4). The MCP job tools need `mcp-host` (6) and land after it (see tasks group 10). `blob-storage` (7) and `search-and-activity` (8) build on this change.

## Capabilities

### New Capabilities

- `jobs`: durable background jobs: enqueue, claim, leases, retries, dead-lettering, dedup, scheduling, fairness, worker processes, shutdown, and the job admin REST/MCP surface.
- `event-bus`: the CloudEvents outbox, commit-ordered positions, dispatch to module subscribers with cursors, dead-lettering, and retention.
- `client-events`: the SSE endpoint, its authz filtering, `StateChange` messages, resume, reset, heartbeats and limits.

### Modified Capabilities

None (no main specs exist yet).

## Impact

- `server/crates/stube-sdk`: `Jobs`, `Events`, `JobHandler`, `EventHandler` (all `BoxFuture`), contribution types `JobKind`, `RecurringJob`, `EventType`, `EventSubscriber` for the typed `Contributions` registry, and data types `EnqueueRequest`, `NewEvent`, `EventEnvelope`, `ErrorCode`, `TypePattern`; `ModuleCtx::jobs()`/`events()` gated by the `jobs`/`events` capabilities. No new dependencies beyond R5's list.
- New `server/crates/stube-jobs`: queue, scheduler, worker runtime, outbox, sequencer, dispatcher, SSE hub, admin routes and MCP tool contributions, migrations in schema `core`. New deps: `croner` (cron), `jiff` (time zones), `rand`, `async-stream`.
- `server/crates/stube`: wires `stube-jobs`; new `worker` subcommand; `[jobs]` config section (with `[jobs.queues.<q>]`, `[jobs.events]`, `[jobs.sse]`).
- OpenAPI document grows; `stube_api` is regenerated and `stube_core` gains an event-stream client that triggers `/changes`.
- Postgres: one long-lived `LISTEN` connection per process; a dedicated cluster is recommended because event sequencing waits on the cluster-wide transaction horizon.
