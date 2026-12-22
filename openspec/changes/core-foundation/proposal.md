# Proposal

## Why

Every other core change (api-gateway, identity, authorization, jobs-and-events, mcp-host, blob-storage, search-and-activity) and every future module needs the same base: a versioned module contract, a database with per-household isolation, one ID format, one error format, one configuration story, sealed storage of secrets and basic operability. Future modules (calendar with CalDAV, contacts with CardDAV, notes, tasks, bookmarks, music) must fit that contract without changing it. Today the server has a two-field `Manifest`, no database and env-only configuration.

## What Changes

- **Module contract (versioned)**: `MODULE_CONTRACT_VERSION` and a manifest declaring contract range, `requires` (ordering only), capabilities (`db`, `blobs`, `search`, `activity`, `jobs`, `events`, `mcp`, `authz`, and the reserved `http_outbound`, `notify`, `mail`, `scratch`), protocols, per-household default, secret keys. `Module` gains migrations, config validation, contributions, `start`/`stop`. Contributions become an open typed registry that later changes fill with their own types. Core crates contribute through a built-in `core` pseudo-module; core ids are reserved.
- **`ModuleCtx` and `TxScope`**: modules open transactions only from host-minted scopes (principal, job, event), never from a bare household ID.
- **`Principal`** (final shape, with `auth_time`), **`TokenVerifier`**, **`AppPasswordVerifier`** and **`LinkLookup`** live in `stube-sdk`; identity implements the verifiers, authorization implements `LinkLookup`.
- **New crate `stube-db`**: pool with per-transaction session hygiene, forward-only schema-only migrations per source, `core.households` (soft delete), `HouseholdTx`/`InstanceTx`, the only policy helpers, and a startup check of roles, schemas and policy expressions.
- **Sealing**: `[server] master_key_file` and a `Sealer` service (AEAD, key versions, derived keys).
- **Household modules**: households turn installed modules on or off and owners purge a module's data; client surfaces let apps integrate modules they were not built with.
- **Object resolution**: modules resolve their global IDs to summaries; core resolves mixed IDs for clients and for search, activity and shares.
- **Settings**: modules declare household and account settings with JSON Schema; core stores and serves them.
- **Portability**: modules contribute exporters/importers in standard formats; core builds household and account export archives as jobs.
- **Global IDs, Problem details, configuration, discovery, observability**: as before; the problem registry is complete (16 core slugs), configuration is sectioned with module secrets, discovery publishes module protocols and allows capability objects.

Placement: core. These are cross-cutting concerns every module (Files, Photos, Calendar, Contacts, Notes, Music) and every later core change depends on.

Dependencies (implementation order R1): none for groups 1 to 16. This is change 1 of 8. Groups 17 to 22 build on api-gateway, authorization, jobs-and-events, mcp-host and blob-storage and say so with `Requires:` lines; the change is archived when all groups have landed.

REST endpoints added or changed:

- `GET /readyz`; `GET /metrics` (admin listener); `GET /.well-known/stube` (extended, backwards compatible); every error becomes `application/problem+json`.
- `GET /api/v1/household/modules`, `PUT /api/v1/household/modules/{id}`, `DELETE /api/v1/household/modules/{id}/data`.
- `POST /api/v1/objects/resolve`.
- `GET /api/v1/settings/{module}`, `PATCH /api/v1/settings/{module}/household`, `PATCH /api/v1/settings/{module}/account`.
- `POST /api/v1/exports`, `GET /api/v1/exports/{id}`.

MCP tools: `core_list_modules`, `core_resolve`, `core_get_settings`, `core_update_settings`. Module toggling, module purge and exports are REST-only (design D14, D17).

CloudEvents: emits `dev.stube.core.module.enabled`, `dev.stube.core.module.disabled` and `dev.stube.core.module.purged`.

Standards: RFC 9457 (problem details), RFC 9562 (UUIDv7), RFC 6901 (JSON Pointer), RFC 7396 (JSON Merge Patch), JSON Schema 2020-12, RFC 8615 (well-known URIs), RFC 5869 (HKDF) with XChaCha20-Poly1305 (draft-irtf-cfrg-xchacha), Semantic Versioning 2.0.0, W3C Trace Context, OpenTelemetry OTLP, Prometheus/OpenMetrics text exposition, TOML 1.0, ZIP (APPNOTE) for export archives; exporters use the module's standard (iCalendar RFC 5545, vCard RFC 6350, XMP).

## Capabilities

### New Capabilities

- `module-runtime`: contract version, manifest, capabilities, contributions, core pseudo-module, well-known claims, ordering, lifecycle and migrations.
- `tenancy`: households and per-household row isolation, transaction scopes and connection hygiene.
- `global-ids`: the global ID format, typed IDs and their parsing.
- `problem-details`: RFC 9457 error responses and the core problem registry.
- `configuration`: sources, sections, precedence, secrets and validation.
- `server-discovery`: the `/.well-known/stube` document and its extension points.
- `observability`: liveness, readiness, logs, traces and metrics.
- `sealing`: the master key and sealed storage of secrets.
- `household-modules`: per-household module enablement, client surfaces and module data purge.
- `object-resolution`: rendering any module's objects from global IDs.
- `settings`: module settings schemas, storage and API.
- `portability`: exporters, importers and export archives.

### Modified Capabilities

None (no specs exist yet).

## Non-goals

- Accounts, memberships, login, token issuance, app passwords and the `TokenVerifier` implementation (`identity`); household lifecycle events (`identity`).
- Route, protocol mount, job, event, tool and authz type contributions and their serving (their owning changes); this change defines the registry they plug into.
- Providers for `notify`, `mail`, `http_outbound` and `scratch`; an import endpoint; per-module database roles; WASM module runtime.
- Any compatibility layer (no OCS, no Nextcloud-style status endpoints, no Subsonic API).

## Impact

- `server/crates/stube-sdk`: the module contract, `ModuleCtx`, `TxScope`, `Principal`, `TokenVerifier`, `Sealer`, `HouseholdModules`, ID types, `Problem`, contribution types of this change. Dependencies within the agreed list plus `thiserror`, `serde_path_to_error`, `semver` (justified in design.md).
- New `server/crates/stube-db`: pool, migrations, RLS helpers, invariants, stores, sealer, test database support (`STUBE_TEST_DATABASE_URL`, else a container started by `testcontainers`).
- `server/crates/stube`: configuration, startup/shutdown, readiness, `CoreModule`, discovery, telemetry, admin listener, core REST handlers and the export job.
- The server requires PostgreSQL 16+ with a non-superuser role without `TEMP`; tests need Docker.
- `clients/packages/stube_core`: `ServerInfo` parses the extended discovery document; the generated Dart client gains the new core endpoints.
- `.claude/skills/verify`, `CLAUDE.md`: updated for Postgres, the new endpoints and the helper-crate rule (R58).
