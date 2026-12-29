---
name: stube-feature
description: Route a new Stube capability to the right shape before writing code — bug fix, module feature, new module, core/SDK extension, or UI component/screen — and list the artifacts and checks that path needs. Use when starting a feature, route, MCP tool, migration, background job, external integration or screen that the specialist skills do not already cover.
---

# Build a Stube feature the Stube way

`openspec/config.yaml` is the constitution, `docs/implementation-playbook.md` is the PR loop, and `docs/mvp-reconciliation.md` is binding where changes overlap. This skill only routes you to the right path and says what that path must produce. The specialist skills hold the detail: `stube-module`, `stube-core-extension`, `stube-ui`, `ui-components`, `verify`.

## Compatibility

When protocol behavior changes, update [the matrix](../../../docs/compatibility.yaml). Run `cd website && npm ci && npm run compatibility && npm test && npm run build`. Never hand-edit the generated guide. Use U for unverified operations and Fixture only for a linked request replay. For Verified, Partial or Failed include an evidence mapping with Stube build, client version, os, date (YYYY-MM-DD) and public https url. Record synthetic steps, device or simulator, results, limitations and workarounds there.

## Core workflow coverage

For a core household or administration task, identify the API operation, MCP tool or resource, web entry point and in-app entry point. Follow the [roadmap](../../../docs/roadmap.md) completion criteria. Split delivery across small PRs and keep missing paths visible in the owning issue. Test an authorized result across clients, denied access and safe retries. Preserve local permission prompts and privileged approvals.

## Start here

Answer in order; stop at the first match.

1. **Is the spec wrong rather than the code?** Amend the owning change's spec, design and tasks with the smallest change, in the same PR, and list it under "Spec amendments". Never fork behaviour around a spec bug.
2. **Is it a defect against behaviour the spec already promises?** Bug-fix path.
3. **Does anything a person or agent can observe change?** No → refactor inside one crate or package, no spec change, no new surface. Yes → OpenSpec change, then choose the owner below.
4. **Who owns the data?** Bytes, files and folders belong to Files; derive in your module and read through `ctx.content()`, never store originals. New domain data belongs to the module that owns its lifecycle.
5. **Is it only what a person sees?** UI path. A screen alone never justifies a server change.
6. **Would a third-party module need it?** Then it is SDK surface, not a private edge between first-party crates: core-extension path. Otherwise a module feature.

| Path                | Pick it when                                                     | Skill                         |
| ------------------- | ---------------------------------------------------------------- | ----------------------------- |
| Bug fix             | Behaviour contradicts an accepted spec or an obvious contract     | none; failing regression test |
| Module feature      | One product area gains or changes behaviour                       | `stube-module`                |
| New module          | A new product area with its own data, routes, jobs, events and UI | `stube-module`                |
| Core/SDK extension  | Two or more modules need it, or the module contract changes       | `stube-core-extension`        |
| UI component/screen | Only a client's presentation or interaction changes               | `stube-ui` + `ui-components`  |

## Required artifacts and checks per path

### Bug fix

- Branch `fix/<slug>`. Confirm the regression test fails without the fix, then commit the test and the fix together; name the test in the PR body.
- If the fix changes agreed behaviour, take path 1 first (amend the change) instead of shipping a quiet spec change.
- Run the focused local checks for what changed and the `verify` skill before opening the PR. Add an endpoint or a forward-only migration only when it restores behaviour an accepted spec already promises. Otherwise take the OpenSpec path.

### Module feature

- An OpenSpec change under `openspec/changes/<change>/` with `proposal.md`, `design.md`, delta specs and `tasks.md`, following the rules in `openspec/config.yaml`. One task group per PR.
- Code in `server/crates/stube-<module>` (service functions, `RouteSpec`s, `ToolSpec`s, jobs, subscribers, migrations in `migrations/`); web UI in the crate's `web/`.
- Tests: a denied-authorization variant for every read and write, REST/MCP parity for every shared capability, the problem `type` and status for every error, and an `Idempotency-Key` retry for every mutation. Write each first.
- Run the focused local checks for what changed, and `make api-client` when the OpenAPI document changed. Run the `verify` skill before opening the PR.

### New module

- Everything above, plus a crate with `[package.metadata.stube] kind = "module"` and a manifest that declares only the capabilities and protocols actually used.
- Own schema `m_<module>`, tenant tables with `household_id` and `core.enable_tenant_isolation`, an `AuthzTypeDef` per object type, an `ObjectResolver`, a `ClientSurface`, a `SettingsSchema`, an `Exporter` and a purge path.
- Register the crate and its Cargo feature in the workspace and the `stube` binary; add its `Jobs`, `EventType`s and `SearchSource`s in the group that first uses them.
- Update the `stube-module` skill (contribution inventory, capability list) in the same PR. A new UI bundle follows the `stube-ui` rules.

### Core or SDK extension

- An OpenSpec change whose proposal names the two or more modules that need the addition, or the cross-cutting concern it serves. Without that, it belongs in a module or a `kind = "helper"` crate.
- Design states additive or breaking, and the bump of each contract the change affects: `MODULE_CONTRACT_VERSION`, `WEB_CONTRACT_VERSION` (bumped independently of `MODULE_CONTRACT_VERSION`) and `@stube/sdk`'s `CONTRACT_VERSION`, plus the WIT mapping (`core-foundation` D18).
- Implement the established pattern: trait in `stube-sdk`, typed `ModuleCtx` accessor gated by a declared `Capability`, implementation in a `kind = "core"` crate registered with `ModuleCtxBuilder::service`. A contribution kind needs a `ContributionValidator`; an unvalidated kind aborts startup on purpose.
- Run the focused local checks for what changed, including `make semver` and the architecture check. Update `stube-module` or `stube-ui` when authors gain or lose surface.

### UI component or screen

- Load `ui-components` before choosing or adding anything, then `stube-ui` for Flutter, web shell and server-rendered pages.
- A first use may stay local and token-driven; the second consumer promotes it to `@stube/ui` or `stube_ui` with a test, and migrates the first call site in that PR.
- Add the component to both inventories (`ui-components` and `stube-ui`) and the package export in the same PR. Accessibility (names, keyboard, focus, axe) belongs to the component, not the screen.
- `make web-check` (or `make dart-check`); `verify` only when the server changed.

## Cross-cutting work inside any path

- **REST route.** A `RouteSpec` with `RouteMeta` (scope, auth methods, idempotency), extracting `HouseholdPrincipal`, returning `Problem`. Annotate it for OpenAPI and regenerate clients with `make api-client`.
- **MCP tool.** A `ToolSpec` with `rest_counterpart`, correct annotations (`read_only`, `destructive`, `idempotent`), `OutputTrust` and an input schema. Use `always_confirm()` when unattended approval must never cover the action. Dispatch calls the same service function as REST; never a second query or a second authorization check. Add a `ParityCase` or a `ParityExemption` with a reason.
- **Migration.** `server/crates/stube-<module>/migrations/000N_<name>.sql`, forward-only and schema-only (the lexer refuses DML, `SET` and `set_config`). Enable RLS through the helpers. The design has a rollback paragraph: restore the pre-upgrade backup and start the previous binary; destructive changes use expand/contract across two releases.
- **Background job.** A `JobKind` or `RecurringJob` with a dedup key, bounded batches (500 rows per transaction), progress in the payload so retries resume, and idempotent writes. From a job or event scope, `write_scoped` and `remove_object_scoped` are restricted to your module's object types and audited as `system`; `reference_scoped` attaches a blob reference from a `PutReceipt` with no account and no audit row, charged to the household.
- **Cross-module content.** Reading another module's bytes with `ctx.content()` needs `Manifest.content_reads` (shown in the household Apps admin) for both paths. Job and event scopes also need an `EventSubscriber` for the object type. A principal with `view` on the object can call `read`. Without `view` on the object, use `read_for` with one of your own objects as `via`: the principal needs `view` on `via`, and `via` must hold a direct relation to the object, or the read returns not-found. Key derived data on `ContentRead.meta.etag`.
- **External integration.** Read-only by default: a Files mount or `ctx.content()`, not a writable remote. Egress goes only through the `http_outbound` capability (SSRF-guarded) and never on a request path; downloaded datasets are one-shot jobs with pinned checksums. Secrets come from configuration `_FILE` keys or the sealer.
- **Web UI for a module.** `server/crates/<module>/web` with `@stube/sdk` and `@stube/vite-plugin`, built to `dist/`, embedded with `stube_web_embed::bundle!("web/dist")`. Never import shell sources.

## Anti-patterns that have actually bitten this repo

1. **Global ID versus UUID in paths.** Deep links, `ClientSurface` routes, events, drag payloads and authz tuples speak `stube:<module>:<type>:<uuidv7>`; a module's own REST paths take its local UUID (`Path<Uuid>`/`IdPath<T>`), and a route that addresses another module's object (Music's `/favourites/{object}`) takes a global ID by contract. Mixing them is the bug: a bare UUID in a deep link does not resolve, and a global ID where `Path<Uuid>` is declared 404s. Convert at the boundary with `Id::from_uuid`.
2. **Per-screen component forks.** A private `<table>`, button or dialog because the shared one was "almost" right. Add a variant plus a test to the shared package; fork only if the shape is genuinely new, and then promote it.
3. **Hand-edited generated clients.** Do not edit `server/openapi.json`, `clients/tools/stube_api_gen/test/fixtures/utoipa.json`, `clients/packages/stube_api/lib/src/generated/`, `clients/swift/StubeAPI/Sources/StubeAPI/Generated/`, `web/packages/sdk/src/generated/openapi.d.ts`, `Cargo.lock` or `pnpm-lock.yaml`. Run `make api-client`, `cargo update` or `pnpm install`; `make api-check` fails on stale output. A new generated artifact gets a generator step in `make check`.
4. **REST without MCP parity.** A second handler, or a tool that authorizes differently. One service, one `ctx.authz()` check, one parity test; a real exception (instance-admin routes, binary streams, sync, share-link token creation) gets a documented exemption.
5. **Migration with no rollback.** A schema change whose design omits the restore path, or a data backfill hidden in SQL. Backfills are per-household jobs on `HouseholdTx`; migrations are schema-only.
6. **Deploying from a stale edge tag.** `edge.yml` rebuilds `ghcr.io/cedricziel/stube:edge` after each successful CI run on `main`, so an older run can finish later and move `edge` back. Deploy `ghcr.io/cedricziel/stube:sha-<merge SHA>` instead, or its digest, and confirm the deployed digest matches that run; otherwise you are debugging the previous binary.
7. **Module-to-module calls or core internals.** `use stube_files::…`, a dependency on a `core` crate, or the `core-mint` feature in a module. It compiles today and blocks third-party parity and WASM later. Extend the SDK instead.
8. **Authorization only at the edge.** A handler that checks once and then calls a helper that trusts its input, or an MCP wrapper with its own check. Every service entry checks; every data test has a denied variant.

## Before you open the PR

- [ ] The owning path is explicit: spec amended, or spec deliberately untouched.
- [ ] A failing test was written first and is named in `tasks.md`; the task is ticked in the same commit.
- [ ] Denied authz per read/write, REST/MCP parity (or exemption), problem `type`/status, idempotency retry.
- [ ] Migration is schema-only, RLS is enabled, the rollback path is stated.
- [ ] `make api-client` committed if OpenAPI changed; `make api-check` clean.
- [ ] UI: inventory and export updated, tokens only, component tests and axe.
- [ ] The focused local checks ran (`make spec-check` for OpenSpec files) and every applicable required CI check passes. `Requires:` lines cite real group numbers and titles.
- [ ] The `verify` skill ran for server changes.
- [ ] `df -h` shows at least 8 GB free before building; use a private `CARGO_TARGET_DIR` and `CARGO_INCREMENTAL=0`.
- [ ] One task group, under about 500 changed lines; title `type(scope): …`; body Problem / Approach / Tests / Security Impact / Risk, plus Spec amendments.
- [ ] The owning skill was updated when a contribution, service, capability or component changed.
- [ ] After merge: the image run for the merge SHA is green, the instance is redeployed by `sha-<merge SHA>` or its digest, and `/readyz` and the build version confirm it.

## When it fails

- **Generated drift or a CI diff:** regenerate and commit; never hand-edit the artifact or the lockfile. Rebase onto `origin/main` immediately before pushing and regenerate instead of merging conflicts.
- **`make spec-check` rejects a `Requires:` line:** `scripts/check-requires.py` names the mismatch; copy the exact group number and title from the target `tasks.md`.
- **Database tests:** they read `STUBE_TEST_DATABASE_URL` and create and drop their own database, or start a container per test through `testcontainers` when it is unset (Docker socket or `DOCKER_HOST`). On the cloud host run `~/opt/bin/pg-stube-ensure` first (see `~/opt/README-stube-test-env.md`).
- **A feature "missing" after deploy:** compare the deployed image digest and build version with the run for the merge SHA; do not debug code that was never shipped.

## Linux Files pilot

From `clients/apps/desktop`, run `dart run bin/stube.dart https://your-server` with a desktop browser and xdg-open. Run `flutter test` there for the engine and graphical window. The command uses browser PKCE and keeps tokens in memory. Use the managed flag on FilesNode to exclude external storage.

Use the desktop package’s `lockHome` before `signIn`. Keep the lock alive through all transfers. The window and terminal share one private journal, browser PKCE session setup and `Pair` engine. Pass a progress callback to receive item results in a window.

For desktop offline copies, use `stube_core/desktop_folder.dart` for direct Home choices, eligibility, verified downloads and Hub's receive-only pass. Bind Hub calls to the current session, household and page. Keep platform-specific file installation local to each host.
For an explicitly approved edit, isolate OfflineDraft per binding and serialize access. Check current consent, local identity and server access on each attempt. Only a fresh unkeyed 204 can precede bytes. Never downgrade a guarded request. Keep unsent recovery outside the paired directory.
