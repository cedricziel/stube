---
name: stube-core-extension
description: Extend the Stube core or its public SDK, by adding a core service, a contribution kind, a capability, a core problem type or a config section, without breaking existing modules. Use when a module needs something `stube-sdk` does not offer, or a task changes `stube-sdk`, `ModuleCtx` or a core crate. Not for building a module on the existing SDK; use stube-module for that.
---

# Extend the core and the SDK

The core stays thin: it owns identity, authorization, blobs, jobs, events, search, activity, the API gateway and the MCP endpoint, and nothing else. Every addition widens the contract that every module, including third-party ones, depends on, so each one needs a reason and a version decision.

## Decide first

1. **Core or module?** A core addition must name two or more modules that need it, or the cross-cutting concern it serves (`openspec/config.yaml`, proposal rules). Otherwise it belongs in a module or in a pure `kind = "helper"` crate, such as an iCalendar parser.
2. **Additive or breaking?** Adding a capability, a contribution kind, a service accessor or a field on a `#[non_exhaustive]` type is a minor contract bump. Changing or removing anything is a major bump of `MODULE_CONTRACT_VERSION`. The design must say which, and `cargo semver-checks` checks it in CI.
3. **Web contract too?** The browser-side module contract (`ModuleContext`, bundle metadata) has its own version, `WEB_CONTRACT_VERSION` in `stube-sdk`, equal to `CONTRACT_VERSION` in `@stube/sdk` (a test keeps them in step). New optional `ctx` members or metadata fields bump its minor, removals or changes its major, independently of `MODULE_CONTRACT_VERSION`. A new field on `WebBundleMeta` is a minor bump of both: the Rust type and the JSON the Vite plugin writes.
4. **Expressible as WIT?** Modules must be able to run as WASM components later. Use plain data and traits, with no callbacks into Rust-only types, and show the WIT mapping in design.md (core-foundation D18 has the existing mapping).

## Patterns

For identity reads, share the authorized service and its output filtering across REST and MCP. For example, `ApiHandle::household_members` checks household permissions before revealing any email addresses.

The contract is defined in `openspec/changes/core-foundation/design.md` (or `openspec/specs/` once archived). Follow the existing patterns rather than inventing new ones:

- **Service** (D4): define the trait in `stube-sdk`, and add a typed accessor on `ModuleCtx` that reads the services map and returns `CapabilityError::NotDeclared` unless the manifest declares the capability. Implement it in a `kind = "core"` crate and register it with `ModuleCtxBuilder::service::<dyn Trait>(arc)`.
- **Actions** (1.50, `household-workflows` D6): `Box<dyn ActionHandler>` under `Capability::Actions`; each `ActionDescriptor` names `<module>.<name>`, is unique and carries a JSON Schema 2020-12 object input with no external `$ref`. The SDK validator checks namespace and schema at startup, while no Records operations are required. The host alone builds `ActionCall` behind `core-mint` from the verified `Principal` (which supplies the household), execution key, action and input, refusing a missing account, missing household or share-link caller; dispatch and invocation-time validation land later. Keep `ActionError` and logs free of private data, and map `actions.wit` records, resource handles and result types alongside the SDK change.
- **Records** (1.36) binds the manifest ID to `RecordStore` and its guarded transaction source. Keep operations in sync with `records.wit` and the testkit provider. A caller supplies neither module ID nor SQL. The host registers the collection authorization type per namespace. Change reader and editor tuples in one authorization write so each visibility change moves the ACL epoch once. Serialize schema and row writes on the collection lock. Keep managed provisioning host-only and preserve the ID and ordinal when renaming fields.
  - Prove the public contract with `inventory_uses_only_public_records_contract`, an SDK-only consumer spanning create, two records, field rename with stable IDs, query, denied access and standalone UTF-8 JSON export joined by field ID. Keep the WIT package version and operations aligned with `MODULE_CONTRACT_VERSION` and native compatibility.
  - Publish Records events through the host-only registry with changed field IDs and no values. Write the structural parent, outbox, change log and replay response in the same transaction.
  - Bind Records continuations to the module, collection, revision, ACL epoch and query with the gateway cursor service. Reauthorize before opening a cursor. Bind field IDs and values as SQL parameters and keep blank cells last in both directions.
  - Use a read-only repeatable-read transaction for Records exports. Check collection visibility in the same snapshot as the metadata and cells. Keep ordinary module writes on read committed for the commit guard.
- **Record comparisons** (`household-workflows` D1-D2, contract 1.52): `Capability::RecordComparisons` (`record-comparisons`) is a host-only opt-in beside `Capability::Records`. Only a provider manifest that declares both opts its `RecordStore` into `with_comparisons()` in `stube/src/ctx.rs`; registration in `Capability::KNOWN`, the real and fake contexts and the server registry matches `Actions`. It adds no `ModuleCtx` accessor and exposes no raw cells or row operations. The host resolves the four global IDs in `ComparisonSource` (`comparison-source` in `records.wit`: `collection`, `row`, `stock`, `minimum`) and validates a live row in the provider's user-managed collection with two distinct decimal fields under the collection lock and current grants. Keep the WIT record and SDK type aligned.
- **Transactional idempotency**: when a route mutation and its replay response must
  be atomic, complete the gateway-issued idempotency ticket on the route's existing
  transaction connection before commit. `StoredResponse::for_replay` is the shared
  policy used by gateway capture and transactional completion: it rejects 5xx and
  retains only `Content-Type`, `Location` and `ETag`. If storing the response fails,
  return an error and let the transaction roll back; do not treat replay storage as
  best-effort.
- **Contribution kind** (D3): add a type implementing `Contribution` (`kind`, optional `key` for uniqueness, optional `required_capability`) plus a `ContributionValidator`. A kind without a validator aborts startup on purpose. An invalid item aborts startup too. The one exception is `BackgroundActivityProvider` (`background-activity`, module contract 1.9): its design requires a bad provider to cost only itself, so `collect` removes it and reports it in `Collected::refused`. Do not copy this without a design that asks for it, and give such a kind no `key`, because a duplicate key aborts.
- **Read between modules**: to let one module show what another one owns, add a contribution kind for the owner and a service for the reader, as `DateSource` and `Dates` do (`stube-sdk/src/dates.rs`, host in `stube/src/dates.rs`). The host checks that the owner is on, runs it in its own context with the caller's scope, refuses jobs and events, drops foreign objects and hides the texts of errors. Prefer this to events when a copy could outlive the access.
- **Capability** (D2): add it to `Capability`. Startup fails when a module declares a capability that no provider serves.
- **Shared module code**: when a second module needs the same rules on top of existing services, move them into a `stube-sdk` module that takes `ModuleCtx` and the transaction, as `stube_sdk::collections` does for private, shared and added collections. It adds no service and no WIT change beyond the version, because a component compiles it in. The first module's tests must pass unchanged. Test it in `stube-sdk/tests/` with a module that has nothing else, against the real engine and database.
- **Search statement**: every statement on `core.search_documents` that serves a query calls the table `d` and carries `visible_to_caller!` from `stube-search/src/audience.rs`. It keeps items whose collection decides who sees them out before ranking, counting and paging; a test reads the source for it. Prove a new path with `ways_to_ask` in `stube-search/tests/audience.rs`.
- **Second app of a module** (notes-app D1): an `AppEntry` in `ClientSurface.apps`. The UI manifest lists it like a module with `app_of`, so shells need no special case. Prefer it to a module that would own no data.
- **Household launcher entries** (household-apps): `ClientSurface::dynamic_apps()` advertises discovery on the owning module. Keep per-member results out of shared metadata and validate access again on launch.
- **Problem type** (D8): core slugs live in the problem-details registry with a fixed status. Module-specific errors use `Problem::module`, not new core slugs.
- **Config** (D9): each crate registers its own TOML section; unknown keys fail startup.
- **Instance-admin route** (files D25): a `RouteSpec` marked with `with_instance_admin()` mounts at `/api/v<major>/admin/<module>/…`, requires `instance:admin` with step-up on unsafe methods, binds no household and is documented under the `admin` tag. `POST` is accepted, and `Idempotency-Key` works in a key space of its own for server admins.
- **Instance settings** (files D25): a module contributes an `InstanceSettingsSchema` (one JSON Schema 2020-12 document whose defaults startup validates) and reads and writes its own document through `ctx.instance_settings()`: `get` (cached 5 s) from any scope, `put` (a full document) and `patch` (an atomic RFC 7396 update) only for an `instance:admin` principal, validated with a pointer per invalid member. `current` reads the stored document with its version, and `change` is a `patch` with `If-Match` that also writes an `InstanceAuditEntry`, whose details are a JSON object, in the same transaction (both contract 1.38). Only server admins read those entries (`GET /api/v1/admin/audit`), so a server path may go there and into no other audit log. `last_restore` names the newest restore of the database: a document that describes this computer may be wrong after it. Rows live in `core.module_instance_settings` in instance scope, which no module transaction reaches.

## Crate rules

`stube-sdk` (`kind = "sdk"`) depends on helper crates only. Core crates (`kind = "core"`) may depend on the SDK, and the SDK never depends on them. Host-only constructors sit behind the `core-mint` feature, which module crates may not enable. `make check` enforces all of this.

## Before you report done

- Update the `stube-module` skill when module authors gain or lose a contribution, service or capability.
- Run the focused local checks for what changed and the `verify` skill before opening the PR, then make every applicable required CI check pass. Regenerate the Dart client if the OpenAPI document changed.
