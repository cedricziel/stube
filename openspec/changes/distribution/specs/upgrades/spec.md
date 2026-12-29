# Spec Delta: upgrades

## Purpose

Defines how a running Stube instance moves to a new release without losing data: a command that plans the migrations, takes a database backup first, migrates, and a guard that stops the server from migrating an existing database without that backup. Migrations stay forward-only; rollback is restoring the backup.

## ADDED Requirements

### Requirement: `stube upgrade` makes a copy before an update

`stube upgrade` SHALL run before the server in the Compose stack, after provisioning. It reads the applied migrations with the backup login, compares them to the binary's, and, when the database holds data and a migration is pending, writes a database-only `pre-upgrade` set to the backup destination and checks it. The server migrates afterwards, as it does today.

#### Scenario: Pending migrations

- **WHEN** the database holds data and the binary embeds a migration it lacks
- **THEN** a complete `pre-upgrade` set is written and checked, then `stube upgrade` exits 0 and the server migrates

#### Scenario: Nothing pending

- **WHEN** the database holds every migration the binary embeds
- **THEN** `stube upgrade` writes no set and exits 0

#### Scenario: Fresh database

- **WHEN** the database has no applied migrations
- **THEN** `stube upgrade` writes no set (nothing to protect) and exits 0

#### Scenario: Database newer than the binary

- **WHEN** the database has a migration the binary does not embed
- **THEN** `stube upgrade` exits 2 before writing anything, naming the source and version, saying the server is older than the data and pointing to going back with the copy made before the update

### Requirement: The plan is read-only

`stube upgrade --plan` SHALL print the pending migrations per source, and whether a copy would be made, without writing to the database or the destination.

#### Scenario: Plan output

- **WHEN** `stube upgrade --plan` runs
- **THEN** it prints what is pending and what it would do, changes nothing and exits 0

### Requirement: A pre-upgrade copy precedes every migration of existing data

A `pre-upgrade` set SHALL be written to `<backups>/pre-upgrade/` before the server applies the first pending migration of a database that holds data. It holds `database.dump` and a `manifest.json` with `kind: "pre-upgrade"`, `blobs.mode: "none"` and `status: "complete"` only after the dump is checksummed and read back. It copies no files.

#### Scenario: Every run makes a new copy

- **WHEN** `stube upgrade` runs again, whatever the state of the database
- **THEN** a new set is written

#### Scenario: A half-applied update keeps the copy made before it

- **WHEN** an update applies some migrations and fails, and a retry and a second retry each write a set
- **THEN** the set made before the first attempt is still there, and only the newest set of each state of the applied migrations is kept

#### Scenario: Two states are kept

- **WHEN** sets of a third state of the applied migrations verify
- **THEN** the sets of the oldest state are removed, and no `scheduled` or `manual` set is touched

#### Scenario: Another backup is running

- **WHEN** a scheduled backup holds the destination
- **THEN** `stube upgrade` waits for it up to 30 minutes, then fails like an unreachable destination

### Requirement: A missing destination never blocks an update

When no backup destination is configured, `stube upgrade` SHALL log one line saying the update runs without a copy and why, and exit 0. The server SHALL not refuse to migrate for lack of a copy.

#### Scenario: No destination

- **WHEN** no backup destination is configured and a migration is pending
- **THEN** `stube upgrade` prints that the update runs without a copy and exits 0

### Requirement: A destination that cannot take the copy stops the update

When a destination is configured but its marker is missing, it is full or it cannot be reached, `stube upgrade` SHALL exit 2 naming the cause before anything is changed, so the server does not start. `STUBE_UPGRADE__WITHOUT_COPY=true` SHALL let the update go on, and `stube upgrade` SHALL then log a warning naming the cause.

#### Scenario: Destination full

- **WHEN** the destination has no room for the set
- **THEN** no set remains, no earlier set is removed, the message names the full destination and `STUBE_UPGRADE__WITHOUT_COPY`, and the exit status is 2

#### Scenario: Switch set

- **WHEN** the destination is full and `STUBE_UPGRADE__WITHOUT_COPY=true`
- **THEN** `stube upgrade` warns that it goes on without a copy and exits 0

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

### Requirement: Going back means restoring the copy and starting the old image

Going back SHALL consist of stopping the stack, restoring the newest `pre-upgrade` set with `stube restore --from SET --keep-files` into an empty database, and starting the previous image. `--keep-files` leaves the existing file store alone and lists every file the restored database holds whose content is missing from it; the exit status is then 3.

#### Scenario: Going back inside the window

- **WHEN** an operator restores the latest `pre-upgrade` set and starts the previous image
- **THEN** the server starts, no file is missing, and data written after the copy is absent

#### Scenario: A file removed after the copy

- **WHEN** a file the restored database holds has had its content removed from the store
- **THEN** `stube restore --keep-files` finishes, names the file and exits 3

#### Scenario: A database-only set without the flag

- **WHEN** `stube restore` is given a `pre-upgrade` set without `--keep-files`
- **THEN** it refuses, changes nothing and says to use `--keep-files`

### Requirement: An instance admin sees whether the last update had a copy

`stube upgrade` SHALL leave what became of an update that changes the schema in `update.json` next to the master key file, and `GET /api/v1/system/backup` and MCP `core_backup_status` SHALL return it as `last_update`, `null` when there is none. It SHALL NOT be a value of `alert`, which shipped clients decode strictly. Web Admin and Hub Settings SHALL show it with its time, outcome and any recorded reason.

#### Scenario: The admin sees the last update in both clients

- **WHEN** an instance admin opens the backup overview in web Admin or Hub Settings
- **THEN** each shows whether the last update copied the database, had no destination, ran without the copy step, or could not make the copy, with its reason when recorded or that none was recorded
- **AND** a missing record shows no update line, and a refused read clears the previous update line with the report

#### Scenario: What the record holds

- **WHEN** an update that changes the schema ran `stube upgrade`
- **THEN** the record holds when it ran, `copied`, `no_destination` or `without_copy` (with the cause for the last), and the server adds `no_step` when an update reached it without the step, replaces the record of the update before, and needs no setting that an older server would refuse
- **AND** a record that cannot be read is no record

#### Scenario: The switch was needed

- **WHEN** the destination could not take the copy and `STUBE_UPGRADE__WITHOUT_COPY=true` let the update go on
- **THEN** `last_update.outcome` is `without_copy` and `reason` says why

#### Scenario: No destination

- **WHEN** no destination is configured
- **THEN** `last_update.outcome` is `no_destination`

#### Scenario: The update ran without the step

- **WHEN** the server starts on a database whose ledger was not empty and applies at least one migration, and `update.json` is missing, unreadable, or its `at` is not later than the newest `applied_at` the ledger held before this start migrated
- **THEN** the server writes the record with `outcome` `no_step`, `reason` `null` and `at` the database's time before it migrated, and logs that this update ran without the copy step
- **AND** it needs no backup login and never stops the start; when the file cannot be written, only the log line remains

#### Scenario: The step ran for this update

- **WHEN** the server applies migrations and `update.json` has an `at` later than the newest earlier `applied_at`
- **THEN** the record is left as the step wrote it

#### Scenario: A start that dies half-way

- **WHEN** a start applied some of the migrations of an update and died before the next one, and the container restarts without the step running again
- **THEN** the record keeps what was decided for that update: a `copied` record stays `copied` and a `no_step` record stays `no_step`
- **AND** the server wrote that decision before the first migration, as a mark on the record (a member `GET /api/v1/system/backup` and MCP never return), took a marked record for the decision of the start before, and cleared the mark once a start migrated everything, so a later update is judged on its own
- **AND** when the mark cannot be written or cleared, only a log line remains and the start goes on

#### Scenario: Nothing to note

- **WHEN** the database is new (the ledger was empty), no migration was applied by this start, or the server restarts after an update
- **THEN** the record is not touched

#### Scenario: Nothing was recorded

- **WHEN** no update has run `stube upgrade`, or the install has no such step
- **THEN** `last_update` is `null`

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
