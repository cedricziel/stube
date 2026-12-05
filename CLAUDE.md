# Stube

Modular, self-hosted home server: a thin Rust core, feature modules, Flutter apps, MCP built in. The architecture principles live in `openspec/config.yaml`; read them before proposing a change.

## Commands

- `make check`: everything CI runs (rustfmt, clippy with `-D warnings`, Rust tests, `dart format`, `dart analyze --fatal-infos`, Dart tests).
- `make fmt`: format Rust and Dart.
- `cargo run -p stube`: run the server (`STUBE_LISTEN`, default `127.0.0.1:8080`).
- Run the project `verify` skill before opening a PR.

## Layout

- `server/crates/stube-core`: module contract (`Module`, `Manifest`) and `Registry`.
- `server/crates/stube`: server binary and HTTP routes (`/healthz`, `/.well-known/stube`).
- `server/crates/stube-<module>`: one crate per module (none yet).
- `clients/`: Dart pub workspace. `packages/stube_*` are shared; `apps/` holds the Flutter apps (none yet).
- `openspec/`: specs and changes.

## Rules

- Non-trivial work starts as an OpenSpec change (`/openspec-propose`).
- Modules depend on `stube-core` only, never on another module.
- Commit scopes: `core`, `mcp`, `server`, `files`, `photos`, `ml`, `sdk`, `ui`, `app-files`, `app-photos`, `openspec`, `ci`, `deps`.
- Pin GitHub Actions to full commit SHAs with the version as a trailing comment.
