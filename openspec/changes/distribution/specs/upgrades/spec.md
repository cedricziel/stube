# Spec Delta: upgrades

## Purpose

Defines how a running Stube instance moves to a new release without losing data: a command that plans the migrations, takes a database backup first, migrates, and a guard that stops the server from migrating an existing database without that backup. Migrations stay forward-only; rollback is restoring the backup.

## ADDED Requirements

### Requirement: `stube upgrade` is the single upgrade entry point

`stube upgrade` SHALL run these steps in order and stop at the first failure: provision (first-run-setup), preflight, plan, pre-upgrade backup (when required), migrate, record. It SHALL exit 0 only when the database is migrated to the binary's migration set and the backup, if required, is complete. The Compose stack and the TrueNAS app SHALL run it as a one-shot container before `stube serve`.

#### Scenario: Nothing pending

- **WHEN** the database already holds every migration the binary embeds
- **THEN** `stube upgrade` takes no backup, applies nothing, records the running version and exits 0

#### Scenario: Pending migrations

- **WHEN** the binary embeds 3 migrations the database lacks
- **THEN** `stube upgrade` writes a complete pre-upgrade backup set, applies the 3 migrations in order, records the version and exits 0

#### Scenario: Fresh database

- **WHEN** the database has no applied migrations
- **THEN** `stube upgrade` provisions, takes no backup (nothing to protect), migrates and exits 0

#### Scenario: Step order on failure

- **WHEN** the pre-upgrade backup fails
- **THEN** no migration is applied and the exit status is non-zero

### Requirement: The plan is read-only and exact

The step "plan" SHALL list the pending migrations per source (`core/<crate>`, `m_<module>`) without applying any, using a read-only call of the migration runner. It SHALL compute `from_set_digest` (SHA-256 over the sorted applied `(source, version, checksum)` rows) and `to_set_digest` (the same over the binary's embedded set), and print both with the pending list.

#### Scenario: Plan output

- **WHEN** `stube upgrade --plan` runs
- **THEN** it prints the pending migrations and both digests, changes nothing in the database or the backup directory, and exits 0

#### Scenario: Database newer than the binary

- **WHEN** the database has a migration the binary does not embed
- **THEN** `stube upgrade` exits non-zero before taking a backup, naming the source and version, stating that the binary is older than the data, and pointing to the restore procedure

### Requirement: A pre-upgrade backup precedes every migration of existing data

When the database has applied migrations and the plan is non-empty, `stube upgrade` SHALL create a pre-upgrade backup set (backup-restore) of the database in `<backups>/pre-upgrade/` before applying the first migration. The set SHALL record `from_version`, `to_version`, `from_set_digest`, `to_set_digest` and a `status` that is `complete` only after the dump is written, its checksum recorded and `pg_restore --list` has read it. Blobs are not copied by a pre-upgrade backup.

#### Scenario: Backup contents

- **WHEN** a pre-upgrade backup completes
- **THEN** the set directory holds `database.dump`, `manifest.json` with `status: "complete"`, the key fingerprints and the checksum of the dump

#### Scenario: Backup role unavailable

- **WHEN** the `stube_backup` credential file is missing or rejected
- **THEN** `stube upgrade` re-provisions it (first-run-setup) and retries once, and fails without migrating if the second attempt fails

#### Scenario: Not enough space

- **WHEN** the free space in `<backups>` is below `upgrade.min_free_space_factor` (default 1.5) times the database size
- **THEN** `stube upgrade` fails before dumping, naming the free space and the needed space, and applies no migration

#### Scenario: Crash between backup and migration

- **WHEN** `stube upgrade` is killed after the backup completed and before the first migration, and then runs again
- **THEN** it finds the complete set whose `to_set_digest` equals the binary's and whose `from_set_digest` matches the database, creates no second backup and migrates

#### Scenario: Crash during migration

- **WHEN** `stube upgrade` is killed after 1 of 3 migrations and runs again
- **THEN** it reuses the existing backup (taken before the first migration), applies the remaining 2, and the backup's `from_set_digest` is the original one

#### Scenario: Concurrent runs

- **WHEN** two `stube upgrade` processes start together
- **THEN** one waits for the backup directory lock, then finds the other's complete backup and applies nothing

### Requirement: The server refuses to migrate existing data without the backup

`stube serve` SHALL apply pending migrations to a database that already has applied migrations only when `<backups>/pre-upgrade/` holds a complete set whose `to_set_digest` equals the binary's embedded digest and whose `from_set_digest` is a prefix of the database's applied set. Otherwise it SHALL exit 1 without applying a migration, naming `stube upgrade` as the fix. On an empty database the guard does not apply. This amends core-foundation's startup sequence (design D11 step 6).

#### Scenario: Server started on the new image without upgrade

- **WHEN** `stube serve` starts against an older database and no matching complete set exists
- **THEN** it exits 1, logs that `stube upgrade` must run first, and no migration is applied

#### Scenario: Matching backup present

- **WHEN** the one-shot `upgrade` completed and the server starts
- **THEN** no migration is pending, the guard finds nothing to do and the server reaches readiness

#### Scenario: Empty database

- **WHEN** the database has no applied migrations
- **THEN** `stube serve` migrates without a backup, as before

### Requirement: The guard can be disabled explicitly and visibly

`[upgrade] require_backup = false` SHALL disable the guard, log a warning at every start, and be reported by `GET /api/v1/admin/system` as `upgrade.backup_required: false`.

#### Scenario: Development override at start

- **WHEN** `STUBE_UPGRADE__REQUIRE_BACKUP=false` is set and migrations are pending
- **THEN** the server migrates and logs a warning naming the override

### Requirement: Migrations stay forward-only and releases cannot be skipped past a contract step

The binary SHALL embed `MIN_UPGRADE_FROM`, the oldest release a database may come from. `stube upgrade` SHALL read the version recorded by the last successful run (`core.instance_state`, key `deployed`) and refuse when it is older than `MIN_UPGRADE_FROM`, naming the release to install first. A release that contains a "contract" step of an expand/contract migration SHALL raise `MIN_UPGRADE_FROM` to the release that contained the matching "expand" step. No down migrations exist and none are run.

#### Scenario: Skipping a release

- **WHEN** the database was last upgraded by `0.2.0`, the binary is `0.5.0` and its `MIN_UPGRADE_FROM` is `0.4.0`
- **THEN** `stube upgrade` fails naming `0.4.0` as the release to install first, and takes no backup and applies no migration

#### Scenario: Supported step

- **WHEN** the recorded version is `0.4.1` and `MIN_UPGRADE_FROM` is `0.4.0`
- **THEN** `stube upgrade` proceeds

#### Scenario: No recorded version

- **WHEN** the database has applied migrations but no `deployed` record
- **THEN** `stube upgrade` proceeds only if the applied set is a prefix of the binary's embedded set, and otherwise exits 2 naming the first migration that differs

### Requirement: Rolling back means restoring the backup and starting the old image

A rollback SHALL consist of stopping the stack, restoring the pre-upgrade set with `stube restore` and starting the previous image version. `GET /api/v1/admin/system` SHALL report `rollback_window_ends_at`, which is the backup's creation time plus `blobs.gc_grace`.

#### Scenario: Rollback inside the window

- **WHEN** an operator restores the latest pre-upgrade set 2 days after the upgrade and starts the previous image
- **THEN** the server starts, `stube restore` reports no missing blob, and data written after the backup is absent

#### Scenario: Rollback after the window

- **WHEN** an operator restores a set older than `blobs.gc_grace`
- **THEN** `stube restore` verifies blob presence and lists every `present` blob row whose object is missing, exit status 3, so the operator knows data is incomplete

#### Scenario: Window in the status

- **WHEN** a pre-upgrade backup was taken at T and `blobs.gc_grace` is 7 days
- **THEN** `GET /api/v1/admin/system` reports `rollback_window_ends_at` = T + 7 days

### Requirement: The rollback window is documented

The documentation SHALL state that a rollback is complete until the earlier of the next successful upgrade and `blobs.gc_grace` (default 7 days) after the backup, because blobs released after the backup may be collected and a restored database would reference them.

#### Scenario: Window in the documentation

- **WHEN** `docs/operations/upgrade.md` is read
- **THEN** it states the window and names `blobs.gc_grace` as its bound

### Requirement: Stack components move together

Compose and TrueNAS definitions SHALL pin `stube` and `stube-ml` to the same release, and `make deploy-check` SHALL fail when they differ. The pinned database image changes only in a release whose notes describe the procedure; `stube upgrade` SHALL refuse when its bundled PostgreSQL client tools are older than the database's major version.

#### Scenario: Mixed versions in the definition

- **WHEN** `compose.yaml` pins `stube` `0.3.0` and `stube-ml` `0.2.0`
- **THEN** `make deploy-check` fails naming both

#### Scenario: Newer database than tools

- **WHEN** the database is PostgreSQL 18 and the tools are 17
- **THEN** `stube upgrade` exits non-zero naming both majors before any backup attempt

### Requirement: A PostgreSQL major upgrade is a dump and restore

A release that changes the pinned database major SHALL document this procedure for Compose: take a full backup, stop the stack, replace the `db` volume, start `db`, run `stube restore`, start the stack. On TrueNAS the library's Postgres upgrade helper MAY perform an in-place upgrade; the pre-upgrade backup SHALL still be taken first.

#### Scenario: Major bump via restore

- **WHEN** the operator follows the Compose procedure from PostgreSQL 17 to 18 in the smoke test
- **THEN** the restored instance passes the data checks of the smoke test

### Requirement: Upgrade status is visible without a shell

`GET /api/v1/admin/system` SHALL report `migrations.pending`, the last recorded `deployed` version and time, and the latest pre-upgrade backup summary, so the Admin app can show whether the instance is current and whether a rollback is possible.

#### Scenario: Status after an upgrade

- **WHEN** an upgrade finished a minute ago
- **THEN** the endpoint reports `migrations.pending: 0`, the new `deployed.version` and the pre-upgrade backup with `status: "complete"`

### Requirement: Failed upgrades are loud

`stube upgrade` SHALL exit with distinct non-zero statuses: 1 for a failure after validation, 2 for invalid configuration or refused preconditions (database newer than binary, skipped release, major mismatch, no space), 3 for a restore verification failure. The one-shot container's non-zero exit SHALL prevent the server from starting.

#### Scenario: Refused precondition

- **WHEN** the database is newer than the binary
- **THEN** `stube upgrade` exits with status 2 and the stack's `stube` service does not start
