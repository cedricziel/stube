## Context

See `proposal.md` for motivation and `specs/jobs/worker-module-context/spec.md` for the behavior contract. `worker::serve` currently validates selected queues, verifies the database schema, then starts the job runtime and admin listener. It does not construct `SharedServices` or `ModuleCtx`; normal server startup constructs these from loaded modules and capability declarations.

## Goals / Non-Goals

**Goals:** Reuse the server's service construction and module capability checks for the subset of modules whose registered job kinds use a selected queue. Give modules an explicit worker-ready callback that remains expressible in the module SDK/WIT contract.

**Non-Goals:** Full module startup/teardown, public route or event-router registration, changing which process claims each queue, or broadening a module's manifest capabilities.

## Decisions

- Factor startup so the worker can validate current migrations and open the same sealer/blob dependencies used by `SharedServices` without running migrations. Keep `startup::start` as the migration-owning server path; workers continue to reject stale schemas.
- Determine context recipients from registered job-kind owners intersected with the worker's configured queues. Build each context with the existing `module_ctx` capability-binding path. Do not initialize contexts for unrelated modules.
- Add a default no-op `Module::worker_context_ready(ModuleCtx)` hook. Call it after service construction and before `Runtime::start`; never call `start` or `stop` for these recipients. A hook error aborts worker startup and names the module.
- Give selected modules that declare `scratch` a unique worker-only scratch root below the configured scratch directory. Remove that root when worker services drop; never reset or share the server's per-module scratch directory or quota counters.
- Express the additive hook in the SDK's WIT-facing module contract and increment its minor contract version. Update the contract fixture and compatibility tests in the same commit. Existing modules retain source compatibility through the default implementation.
- Keep `JobCtx` unchanged. The callback gives modules the same retained-context pattern available in server startup without placing `ModuleCtx` into every job invocation or widening job-handler authority.

Alternatives considered: calling `Module::start` in workers would also start module-owned public/event services and require matching shutdown semantics; putting `ModuleCtx` directly in `JobCtx` would change every handler contract and create a second context-binding route. Both are broader than the queue-owner need.

## Risks / Trade-offs

- [Worker callback may perform module-specific side effects] → Document it as context acquisition only; do not invoke the full lifecycle, and fail startup on callback error.
- [Startup refactor could accidentally run migrations in workers] → Keep migration ownership explicit and test that worker startup uses only `connect_current` behavior.
- [SDK/WIT versions can drift] → Update the WIT package, generated contract fixtures and version assertions together; run architecture and SDK checks.

## Migration Plan

No database migration or persisted format change. Deploy the additive SDK/WIT contract with a default hook; modules opt in as they need retained worker contexts. Rollback by reverting the worker-context code and version bump; no data rollback is required.
