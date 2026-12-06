# Stube

Modular, self-hosted home server: a thin Rust core, feature modules, Flutter apps, MCP built in. The architecture principles live in `openspec/config.yaml`; read them before proposing a change.

## Commands

- `make check`: everything CI runs (rustfmt, clippy with `-D warnings`, rustdoc, Rust tests, `cargo deny`, `scripts/check-architecture.py`, `dart format`, `dart analyze --fatal-infos`, Dart tests).
- `make fmt`: format Rust and Dart.
- `cargo run -p stube`: run the server. It needs PostgreSQL: set `STUBE_DATABASE__URL` (a non-superuser role without `TEMP`; the server checks) and optionally `STUBE_SERVER__LISTEN` (default `127.0.0.1:8080`) and `STUBE_SERVER__DATA_DIR` (default `./data`). It answers `not-ready` until migrations ran; `/readyz` says when it is ready.
- Run the project `verify` skill before opening a PR.

## Layout

- `server/crates/stube-sdk`: public module SDK: module contract (`Module`, `Manifest`) and `Registry`.
- `server/crates/stube`: server binary and HTTP routes (`/healthz`, `/.well-known/stube`).
- `server/crates/stube-<module>`: one crate per module (none yet).
- `clients/`: Dart pub workspace. `packages/stube_*` are shared; `apps/` holds the Flutter apps (none yet).
- `openspec/`: specs and changes.

## Rules

- Non-trivial work starts as an OpenSpec change (`/openspec-propose`).
- Modules, first-party ones included, depend only on `stube-sdk` plus pure helper crates without service access (R58); never on another module, a core crate or the host-only `core-mint` feature. If the SDK lacks something, extend it (`stube-core-extension` skill).
- Every workspace crate declares `[package.metadata.stube] kind = "core|sdk|helper|module|bin"`; `scripts/check-architecture.py` enforces which kinds may depend on which (modules may use only `sdk` and `helper` crates, never core internals).
- Lint suppressions must be `#[expect(..., reason = "...")]` (Rust) or a fix; `#[allow]` is denied. Fix violations rather than silencing them.
- Commit scopes: `core`, `mcp`, `server`, `files`, `photos`, `ml`, `sdk`, `ui`, `app-files`, `app-photos`, `openspec`, `ci`, `deps`.
- Pin GitHub Actions to full commit SHAs with the version as a trailing comment.
