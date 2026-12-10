# Proposal

## Why

Rust crate dependency rules are checked in CI, but equivalent boundaries across Dart and web packages are not. This leaves an important part of the modular architecture dependent on review and makes accidental cross-package coupling easy to introduce.

## What Changes

- Add static checks for Dart package dependencies and imports, and web workspace dependencies and imports, using explicit allowed dependency maps.
- Run those checks from `make check` and provide focused tests for permitted and forbidden edges.
- Document the boundary rules and their maintenance process in the relevant client and web contribution guidance.

## Capabilities

### New Capabilities

None. This is a tooling-only change and does not change product behavior or public contracts.

### Modified Capabilities

None.

## Impact

Core tooling only: scripts, script tests, `Makefile`, and client/web contribution documentation. No REST endpoints, MCP tools or resources, database schema, generated artifacts, runtime dependencies, or module contract versions change. No external standard applies; this is an internal architecture check. Reuse detection beyond package boundaries is out of scope because automated duplication findings are too noisy to define architectural intent.
