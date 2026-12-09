# Design

## Context

See [proposal.md](proposal.md). CI uses PostgreSQL 16; the deployed image in `deploy/image/versions.toml` is PostgreSQL 17. PostgreSQL 19 is test-only here.

## Goals / Non-Goals

**Goals:** Run the Rust database suite on PostgreSQL 16 and 19; apply real Stube migrations to PostgreSQL 17; restore representative rows on PostgreSQL 19; keep the restore command reusable from a checkout and PR CI.

**Non-Goals:** Change the deployed PostgreSQL 17 default, pgvector 0.8.7, runtime code, schemas, or APIs. Run the backup CLI, ML inference, or distribution's end-to-end Compose smoke. Test blob file bytes or upgrade pgvector to 1.0.

## Decisions

### Pin test images to verified multiarch indexes

| Purpose | Image and tag | Index digest | Platforms |
| --- | --- | --- | --- |
| PostgreSQL 16 tests | `pgvector/pgvector:0.8.7-pg16-trixie` | `sha256:c28c0b700f3f1b5eec14082b31ad6e7c8a566d14386323609c615315e7c0ffc8` | amd64, arm64 |
| PostgreSQL 17 source | `pgvector/pgvector:0.8.7-pg17-trixie` | `sha256:89947206f52eac3a9df9b663df7e76987cbdc623be6576b3a524953d568700d7` | amd64, arm64 |
| PostgreSQL 19 tests and target | `pgvector/pgvector:0.8.7-pg19-trixie` | `sha256:ace863afa68a13560603dc7366fad0adb4f5ddd0a21c8f06418195f32e03fa08` | amd64, arm64 |

Docker Registry returned the PostgreSQL 16 and 19 index digests on 2026-12-08. Each index contains runnable `linux/amd64` and `linux/arm64` manifests; its `unknown/unknown` descriptors are attestations. PostgreSQL 17 reuses the existing deployed pin.

### Reuse the Rust suite and restore with PostgreSQL 19 clients

Matrix the existing `rust` job over PostgreSQL 16 and 19. Keep `STUBE_TEST_DATABASE_URL` and `make rust-check`. A dedicated CI job runs `make postgres-compatibility-check`, which starts labelled PG17 and PG19 containers and cleans them up on every exit. The PG19 `pg_dump` client dumps PG17 with `--quote-all-identifiers`; PG19 `pg_restore` restores the custom archive. PostgreSQL documents newer-client dumps from older servers and recommends quoting identifiers for cross-major dumps ([pg_dump documentation](https://www.postgresql.org/docs/19/app-pgdump.html)). A logical restore tests portability; `pg_upgrade` is tied to server data directories and does not exercise that path.

The harness starts the built Stube binary on both databases to apply and validate real migrations and the key check. It creates the application role without superuser or `BYPASSRLS`, installs pgvector 0.8.7 as administrator, and runs fixture SQL through the application role. The fixture adds two households, blob metadata and references, search documents and vectors, and scheduled jobs. It copies the generated test key file separately, excludes the vector extension definition from the archive, and installs the extension on the target before restore.

The test compares ordered migration checksum and key-check rows before and after restore. It checks every fixture table through the actual application login under each household context. The same fixture and Make target remain independent of distribution group 19.5, which owns later nightly end-to-end integration.

## Commands and verified scope

`make rust-check` runs against each CI matrix database. `make postgres-compatibility-check` builds Stube, migrates PostgreSQL 17, seeds the SQL fixture, dumps with PostgreSQL 19 `pg_dump`, restores with PostgreSQL 19 `pg_restore`, and verifies state on PostgreSQL 19. `STUBE_POSTGRES_COMPATIBILITY_FAIL_AFTER_SEED=1 make postgres-compatibility-check` injects a failure and must exit nonzero after reporting cleanup success. The restore check covers database rows and the separately copied test key; it does not check blob bytes, backup tooling, ML, or the distribution nightly harness.

## Database and portability

This change owns no schema or tables and emits or consumes no CloudEvents. The fixture uses existing `core.schema_migrations`, `core.households`, `core.sealing_keys`, `core.blobs`, `core.blob_refs`, `core.search_documents`, `core.search_embeddings`, and `core.jobs`. The custom-format dump carries database rows; the test key remains a separate file. Blob content bytes are outside this database-level check.

## Migration and rollback

There is no database migration. Rollback removes the CI matrix, harness, fixture, Make target, and OpenSpec change; it does not change the PostgreSQL 17 deployed default.

## Risks / Trade-offs

- A privileged RLS check could hide an isolation regression. Run assertions through the non-superuser application role.
- The archive could depend on an unavailable extension. Install pgvector 0.8.7 on the target before restore and exclude its definition.
- Local Docker may be busy or unavailable. Use the dedicated PR CI job and coordinate any local run with Night watch.
- A copied fixture could diverge from the later stack smoke. Keep the seed SQL in one reusable file for distribution group 19.5.
