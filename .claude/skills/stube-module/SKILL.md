---
name: stube-module
description: Build a new Stube feature module (Files, Photos, Calendar, Contacts, Notes, …) or add a capability to an existing one, using only the public SDK. Use when a task adds or changes a module crate, its endpoints, MCP tools, jobs, events, permissions, search, sync protocol or export. Not for changing the core itself; use stube-core-extension for that.
---

# Build or extend a Stube module

A module is a Rust crate that implements `Module` from `stube-sdk` and reaches the core only through `ModuleCtx`. First-party modules get no more access than third-party ones, so if the SDK lacks something you need, stop and use the `stube-core-extension` skill instead of reaching into a core crate.

The contract lives in the core-foundation change (`openspec/changes/core-foundation/`, or `openspec/specs/` once archived): `design.md` D1 to D18 for the types, and the "Module walkthroughs" appendix for worked examples of Files, Photos, Calendar, Contacts, Notes and Music. Read the walkthrough closest to your module first.

## Steps

1. **Propose before coding.** New behaviour starts as an OpenSpec change (the `openspec-propose` skill). `openspec/config.yaml` lists what each artifact must contain.
2. **Create the crate** at `server/crates/stube-<module>` with `[package.metadata.stube] kind = "module"`. Depend only on `stube-sdk` and crates declared `kind = "helper"`; `make check` fails otherwise. Never enable the `core-mint` feature.
3. **Write the manifest.** Choose an id (lowercase, no reserved core ids), the contract range, and declare every capability the module uses (`db`, `blobs`, `search`, `activity`, `jobs`, `events`, `mcp`, `authz`, …). An undeclared capability's `ModuleCtx` accessor returns an error.
4. **Own your data.** Tables live in the module's own schema (`m_<module>`), every tenant row carries `household_id` under row-level security, and migrations are forward-only and schema-only. Open transactions with `ctx.begin(&TxScope::from_principal(&principal))`; never build a scope from a raw household id.
5. **Contribute, don't call.** Register everything through `contribute()`:

   | Need                          | Contribution                                                                   | Defined in                   |
   | ----------------------------- | ------------------------------------------------------------------------------ | ---------------------------- |
   | REST endpoints                | `RouteSpec` (with `RouteMeta`; extract `HouseholdPrincipal`)                   | api-gateway                  |
   | CalDAV, CardDAV, WebDAV       | `ProtocolSpec`, `WellKnownClaim`                                               | api-gateway, core-foundation |
   | MCP tools, resources, prompts | `ToolSpec`, `ResourceSpec`, `PromptSpec`                                       | mcp-host                     |
   | Object types and permissions  | `AuthzTypeDef`                                                                 | authorization                |
   | Background work               | `JobKind`, `RecurringJob`                                                      | jobs-and-events              |
   | Emit or react to changes      | `EventType`, `EventSubscriber` (with `backfill: true` to see existing objects) | jobs-and-events              |
   | Search results                | `SearchSource`                                                                 | search-and-activity          |
   | Links to your objects         | `ObjectResolver`, `ClientSurface`                                              | core-foundation              |
   | Settings forms                | `SettingsSchema`                                                               | core-foundation              |
   | Portability                   | `Exporter`, `Importer`, `PurgeHook`, `SnapshotSource`                          | core-foundation              |

6. **Store file content as blobs.** With `blobs` declared, `ctx.blobs()` gives a handle bound to your module (blob-storage design decision 1). Attach content to your own objects with `reference(tx, principal, hash, owner, grant, hint)` in the same transaction that writes the object, and detach it with `release`. The grant is `Claim` (the caller uploaded or checked it), `Via(object)` (the caller can `view` an object that already references it) or `Receipt` (your handle just `put` it). Check `view` on the owner before `read`. A denied grant is `NotFound`, exactly like an unknown hash.
7. **Never talk to another module directly.** React to its CloudEvents and refer to its objects by global id (`stube:<module>:<type>:<uuidv7>`).
8. **Check authorization on every path.** Each REST handler and MCP tool calls `ctx.authz()` before touching data, and both paths go through the same check.
9. **Errors** are `Problem`s: core slugs, or `Problem::module("<module>", "<slug>", status, title)`, which renders as `urn:stube:problem:<module>:<slug>`.

## Tests a module change needs

The spec rules in `openspec/config.yaml` turn into tests: a denied-authorization variant for every read or write of user data, REST/MCP parity for each capability exposed both ways, the problem `type` and status for each error, and a retry with the same `Idempotency-Key` for each mutation. Write each test first and watch it fail.

## Before you report done

Run `make check`, then the `verify` skill. If the OpenAPI document changed, regenerate the Dart client.
