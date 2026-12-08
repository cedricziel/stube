# Proposal

## Why

CI currently runs PostgreSQL integration tests on PostgreSQL 16, while the deployed database default is PostgreSQL 17. Add PostgreSQL 19 coverage and exercise a seeded logical restore before considering a runtime default change.

## What Changes

- Run the existing Rust database test suite on digest-pinned pgvector 0.8.7 images for PostgreSQL 16 and 19.
- Add a reusable disposable database fixture and a PostgreSQL 17 to 19 logical restore check. Verify migration checksums, application-role RLS across two households, and representative key, blob-reference, search-vector, and job rows.
- Keep the PostgreSQL 17 deployment default and pgvector 0.8.7 unchanged.
- Keep distribution group 19.5 responsible for the nightly end-to-end harness integration. It can reuse this database fixture.

This change adds no REST endpoints or MCP tools. It changes no production data or live Hive instance. PostgreSQL's `pg_dump` and `pg_restore` document the logical dump format and cross-major restore behavior; no separate protocol standard applies.

## Capabilities

### New Capabilities

- `postgres-runtime-compatibility`: CI coverage across PostgreSQL majors and a disposable logical restore check.

### Modified Capabilities

None.

## Impact

The change affects `.github/workflows/ci.yml`, a reusable fixture and restore test under `scripts/postgres-compatibility/`, and focused tests for that harness. It adds no runtime dependency or user-facing behavior. It excludes distribution group 19.5's nightly stack, backup CLI, and ML integration.
