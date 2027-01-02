# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Stube is a modular, self-hosted home server: a thin Rust core, feature modules, Flutter apps, MCP built in. The architecture principles live in `openspec/config.yaml`; read them before proposing a change.

## How we build

These rules exist so a third-party module can do anything a first-party one can, and a household's data stays readable without Stube. Read `.claude/skills/stube-feature/SKILL.md` before adding a feature, module, core capability, screen, route, MCP tool, migration, job or integration.

- **End-user value first (YAGNI).** Every change names who benefits, today's friction, the smallest usable end-to-end outcome and the observable proof of what a person can now do. Support or infrastructure work names a blocked user task or a concrete privacy, data-loss or reliability risk, plus a bounded stop. Prefer existing components and cut speculative abstractions, speculative scale, duplicate proof and busywork. Review challenges, splits or defers in-flight work that lacks this, keeps everyone's edits and never weakens safety, authorization, tenancy or approval rules.
- **Spec before code.** Non-trivial work is an OpenSpec change; each task names the failing test that proves it. If reality disagrees with a spec, amend that change in the same PR and list it under "Spec amendments"; never diverge silently.
- **One task group, one PR.** Land groups in dependency order, under about 500 changed lines, and update the owning skill when a contribution, service or component changes.
- **Thin core, fat SDK.** The core owns identity, authorization, blobs, jobs, events, search, activity, the gateway and MCP. A core addition must name two modules that need it or the cross-cutting concern it serves; modules use only `stube-sdk` plus pure helpers, enforced by `scripts/check-architecture.py`.
- **Events, not calls.** Modules never call each other. Use the ID form the surface defines: global IDs (`stube:<module>:<type>:<uuidv7>`) across modules, in events, deep links and authz tuples; module-local UUIDs in a module's own REST paths.
- **Tenancy is structural.** Tenant tables carry `household_id` under forced RLS; every transaction acts in one household; every data scenario has a denied-authorization variant. A visibility change moves the ACL epoch and forces clients to resync.
- **Standards first.** RFC 9457 problems, OIDC/PKCE, CloudEvents, JMAP-style cursors, WebDAV; no vendor dialect in the core. Every user-facing capability is REST and MCP from one service and one authorization check, with a parity test; a deliberate exception carries a documented `ParityExemption`.
- **Core workflows.** Require the same authorized outcome through API, MCP, web and inside a Stube app. Track missing paths and cross-client evidence in the owning issue as described in `docs/roadmap.md`. Keep the task inside the app after system sign-in or step-up.
- **One UI, variants only.** Use `ui-components`: keep a first use local, promote it on the second consumer, take every value from tokens, and let the component own accessibility.
- **Boundaries.** Seal secrets by purpose and never log them, require step-up for unsafe `instance:admin` mutations, keep egress off the request path, and treat remote sources as read-only.
- **Generated stays generated.** `make api-client` owns the OpenAPI document, the fixture, the Dart and Swift clients and the TypeScript types of the web client; lockfiles come from the package manager. Migrations are schema-only and state their rollback path.
- **Verify, then ship.** Run the focused local checks for what changed, including any that CI does not select for your paths, such as `make check-dart-visuals` after Dart visual changes. Run the `verify` skill before opening the PR, then make every applicable required CI check pass. Run `make check` locally when a change spans areas. After merge, wait for the image built from that commit (`sha-<commit>`) before redeploying the home instance.
- **Keep guidance visual when it helps.** Update user instructions when workflows change; selectively refresh screenshots that help recognize a task or state. Verify captures against shipped UI with synthetic data, label real-widget renders, and put the reproducible command beside the guide. The `guide-pictures` tests in `make web-check` open the screens they picture; a failure names the guide to update and redraw. Prefer Flutter host tests and headless web; use a device or simulator for OS-owned UI. Internal changes and screens where images add little need no capture.

## Commands

- `make check`: the standard full suite. CI selects its jobs by changed paths and does not run the Dart visuals check. The suite covers rustfmt, clippy with `-D warnings`, rustdoc, Rust tests, `cargo deny`, `scripts/check-architecture.py`, `dart format`, `dart analyze --fatal-infos`, Dart tests, and `make web-check`, plus `make spec-check` (`openspec validate --all --strict` and the `check-requires` tests; `make architecture` runs the full `scripts/tests` suite), the Dart visuals check, and the token, deploy, semver and API staleness checks.
- One Rust test: `cargo test -p stube-files <name>`. Database tests use a throwaway database per test (`stube-db`'s `testing` module): on the server named by `STUBE_TEST_DATABASE_URL` (an admin URL) when set, otherwise in a `pgvector/pgvector` container that `testcontainers` starts for each test and removes afterwards. That needs a Docker socket; `testcontainers` ignores the active `docker context`, so set `DOCKER_HOST` for a socket in an unusual place. Containers hold their data in memory, about 0.5 GB each, so lower `RUST_TEST_THREADS` on a small Docker host.
- One Dart test: `cd clients/packages/stube_core && dart test test/<file>.dart`; Flutter packages and apps use `flutter test` instead. One web test: `pnpm exec vitest run <path>` from the root, whose `vitest.config.ts` defines one project per package and module UI.
- `make fmt`: format Rust, Dart and the web workspace.
- `make api-client`: regenerate `server/openapi.json`, the utoipa shape fixture, the generated sources of `stube_api` and of the Swift client, and `web/packages/sdk/src/generated/openapi.d.ts`. `make api-check` fails when any of them is stale.
- `make web-check`: the web workspace alone (frozen `pnpm install`, Prettier, ESLint, `svelte-check`, `tsc`, Vitest in jsdom and, for `web/packages/ui/test/browser`, headless Chromium that it installs through Playwright). Node comes from `.nvmrc`, pnpm from `packageManager` in `package.json`.
- `cargo run -p stube`: run the server. It needs PostgreSQL: set `STUBE_DATABASE__URL` (a non-superuser role without `TEMP`; the server checks) and optionally `STUBE_SERVER__LISTEN` (default `127.0.0.1:8080`) and `STUBE_SERVER__DATA_DIR` (default `./data`). It answers `not-ready` until migrations ran; `/readyz` says when it is ready.

## Layout

- `server/crates/stube-sdk`: public module SDK: module contract (`Module`, `Manifest`) and `Registry`.
- `server/crates/stube`: server binary and HTTP routes (`/healthz`, `/.well-known/stube`).
- `server/crates/stube-gateway`: the API gateway: route table, authentication, scopes, rate limits, idempotency, changes and the OpenAPI document.
- Core crates: `stube-identity`, `stube-authz`, `stube-db`, `stube-blobs`, `stube-jobs`, `stube-search`, `stube-mcp`, `stube-tags`, `stube-wasm` (runs modules built outside Stube), `stube-web` (embeds the built web shell); `stube-testkit` holds test fakes. `stube-ml` is a separate binary, the worker that runs photo and face models beside the server.
- `server/crates/stube-<module>`: one crate per module (Files, Photos, Music). A module's web UI lives in its crate's `web/` folder, joins the pnpm workspace, and is embedded by the crate.
- `clients/`: Dart pub workspace. `packages/stube_*` are shared, including the generated `stube_api` client; `tools/stube_api_gen` generates it and the Swift client `swift/StubeAPI` from `server/openapi.json`; `apps/` holds the Flutter apps (Photos and General today).
- `examples/modules/inventory`: a module built outside the server, with its own Cargo workspace and a copy of four WIT files. `make example-module` builds it and runs it on the server; it needs `wasm-tools`.
- `website/`: the public site (getstube.dev). `npm ci && npm run build` there renders the homepage and the user guides listed in `guides.mjs` from `docs/`; give a new user guide a `description` and `slug` in its front matter, add it to that list, and put contributor-only text between `<!-- contributors -->` and `<!-- /contributors -->`.
- `web/`: pnpm workspace for the web client. `packages/` holds `@stube/*` packages, `tools/` the build and lint tools (`tools/lint` is the `@stube/eslint-plugin`).

## Rules

- Modules, first-party ones included, depend only on `stube-sdk` plus pure helper crates without service access (R58); never on another module, a core crate or the host-only `core-mint` feature. If the SDK lacks something, extend it (`stube-core-extension` skill).
- Every workspace crate declares `[package.metadata.stube] kind = "core|sdk|helper|module|bin"`; `scripts/check-architecture.py` enforces which kinds may depend on which (modules may use only `sdk` and `helper` crates, never core internals).
- Lint suppressions must be `#[expect(..., reason = "...")]` (Rust) or a fix; `#[allow]` is denied. Fix violations rather than silencing them.
- UI work: load `stube-ui` (`.claude/skills/stube-ui/SKILL.md`) and `ui-components` (`.claude/skills/ui-components/SKILL.md`) before choosing, extending or adding any component or screen. Follow the visual review pass in `stube-ui`. One shared implementation with variants, never a per-screen copy; tables and stats follow the contracts in `ui-components`.
- Commit scopes: `core`, `mcp`, `server`, `files`, `photos`, `music`, `ml`, `sdk`, `ui`, `app-files`, `app-photos`, `openspec`, `ci`, `deps`.
- Pin GitHub Actions to full commit SHAs with the version as a trailing comment.
