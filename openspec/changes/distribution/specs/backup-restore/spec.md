# Spec Delta: backup-restore

## Purpose

Defines what a Stube backup is, how it is taken (by hand, on a schedule and before upgrades), how it is verified, and how an instance is restored from it, including the master key that no database backup contains.

## ADDED Requirements

### Requirement: A backup set is a directory with a manifest written last

A backup set SHALL be a directory `<backups>/<kind>/<UTC timestamp>-<version>/` with `kind` one of `pre-upgrade`, `scheduled` or `manual`, holding `database.dump` (PostgreSQL custom format), `manifest.json` and optionally `blobs/`. `manifest.json` SHALL be written last, by atomic rename. A directory without a manifest, or with `status` other than `complete`, SHALL NOT count as a backup.

#### Scenario: Interrupted backup

- **WHEN** a backup is killed after the dump was written and before the manifest rename
- **THEN** the directory has no `manifest.json`, `stube backup list` shows it as `incomplete`, and retention pruning removes it at the next run

#### Scenario: A run that fails

- **WHEN** a backup fails, for instance on a full destination
- **THEN** the run removes the set directory it made and no other

### Requirement: A full destination is named

When a backup fails for lack of room, the command SHALL say that the destination is full and what to do, SHALL remove no earlier set and SHALL leave an empty `.stube-backup-full` file in the destination until an attempt ends otherwise. A failure whose cause is not certain SHALL keep its general message.

#### Scenario: No space left

- **WHEN** a write fails for lack of space, or `pg_dump` fails and under 64 KiB is free
- **THEN** the message says the destination is full and to free space or choose another

#### Scenario: Another failure

- **WHEN** `pg_dump` fails while the destination has room
- **THEN** no full mark is made

### Requirement: An instance admin sees how old the last good backup is

`stube backup` SHALL record each attempt when the database accepts the write. `GET /api/v1/system/backup` and MCP `core_backup_status` SHALL return the last attempt, its outcome and the last success only to a current instance admin without an admin sign-in. REST SHALL require a live web or Hub session. MCP SHALL require a separately approved Hub grant. The server SHALL have no access to the destination and SHALL claim nothing about whether a set still exists. A restore SHALL clear the record.

#### Scenario: A full destination after a good backup

- **WHEN** an attempt finds no room
- **THEN** the admin sees the cause and the age of the last good backup

#### Scenario: A public client ID alone is insufficient

- **WHEN** an instance admin signs in through Photos’ callback or the early desktop callback, or uses a web handoff from that session
- **THEN** REST and MCP refuse with 403 `urn:stube:problem:forbidden` because an app grant must originate at one of Hub’s callbacks. Hub’s private-use callback does not prove that the app is Hub, so this read-only status never includes a secret or a change

#### Scenario: Another credential

- **WHEN** a household owner or member, a share link, a connected app or a token of the admin that is not their first-party web or app session asks
- **THEN** the answer is 403 `urn:stube:problem:forbidden`, or 401 for a wrong audience

#### Scenario: An administrator repeats a status read

- **WHEN** an instance admin reads through Hub and web REST sessions and an approved Hub MCP grant and repeats the request without a change in status
- **THEN** each returns the same recorded times, outcome and alert
- **AND** after removal as instance admin both refuse with `urn:stube:problem:forbidden` (403) even with the original session

#### Scenario: A manual archive is unreadable

- **WHEN** a manual dump exits successfully but its archive cannot be listed
- **THEN** the command fails without publishing a complete manifest or advancing the last success
- **AND** the recorded outcome is `failed` when the database is available

#### Scenario: Recording fails

- **WHEN** the outcome cannot be recorded
- **THEN** the run keeps its original result and the log warns that the server cannot show it
- **AND** the command does not replay the outcome later, which could overwrite a newer success

### Requirement: An instance admin is told when backups stop

The answer SHALL name the first applicable alert. Use `stopped` when the last success is older than eight days, `full` for a full destination, and `failing` for failure with no success in 48 hours or ever. Otherwise return no alert. The web shell SHALL show it on every page to instance admins, who can dismiss it for a day or open backups without managing the household.

#### Scenario: One failed attempt

- **WHEN** an attempt fails a day after a good backup
- **THEN** there is no alert

#### Scenario: The service stops

- **WHEN** the last success is nine days old
- **THEN** the alert is `stopped`, whatever the last outcome, and the report still names that outcome

#### Scenario: An install without backups

- **WHEN** no attempt was ever recorded
- **THEN** nothing is shown

#### Scenario: A closed notice

- **WHEN** the admin closed it and the problem lasts a day longer
- **THEN** it shows again, and it goes after a good backup

#### Scenario: Another alert

- **WHEN** the admin closed `failing` and the destination then becomes full
- **THEN** the `full` notice shows at once

### Requirement: A damaged set is named

When a set or a restore does not match what the manifest records, the command SHALL exit 3 and name the file or table that differs.

#### Scenario: Changed dump

- **WHEN** `database.dump` no longer has the recorded checksum
- **THEN** the message names `database.dump`

### Requirement: The manifest records what a restore needs to know

`manifest.json` SHALL contain `format: 1`, `kind`, `status`, `stube_version`, `created_at`, `postgres_major`, `applied_set_digest`, the dump's size and SHA-256, a blob section and the key fingerprints, and SHALL NOT contain key bytes or credentials. Without `--with-blobs` the blob section says `mode: "referenced"` and `valid_for_restore_until` equals `created_at` plus `blobs.gc_grace`.

#### Scenario: Manifest content

- **WHEN** `stube backup create` completes
- **THEN** `manifest.json` lists the dump checksum, the Postgres major, the applied migration set digest and the key fingerprints, and contains no key material or credential

### Requirement: The database dump is consistent and bypasses row-level security safely

`stube backup create` SHALL connect as the read-only role `stube_backup` (first-run-setup), SHALL hold one transaction open that exports a snapshot, and SHALL run `pg_dump --format=custom --no-owner --no-privileges --schema=core --schema=m_* --snapshot=<id>` so the dump and the blob list read the same instant. The dump SHALL include every `core` and `m_*` table. The server's application role SHALL NOT be used, because forced row-level security would make it dump zero rows.

#### Scenario: Complete dump

- **WHEN** a household has files, photos, music and embeddings
- **THEN** `pg_restore --list database.dump` shows every table of `core` and every `m_*` schema, and a restore reproduces the row counts

#### Scenario: Concurrent writes

- **WHEN** rows are inserted and deleted in several tables while the dump runs
- **THEN** the restored database is a consistent state in which every foreign key holds

#### Scenario: Application role used by mistake

- **WHEN** `stube backup create` is configured with the application URL
- **THEN** it refuses with status 2, stating that the role must have `BYPASSRLS` and be read-only

### Requirement: Blobs are included by explicit choice and verified against the same snapshot

With `--with-blobs` (or `[backup] with_blobs = true`), `stube backup create` SHALL copy each `present` blob listed by `core.blobs` in the exported snapshot into `blobs/v1/<household>/<aa>/<bb>/<hash>` unless the target exists with the same size, and SHALL copy each household's `manifest.jsonl`, `household.json` and the layout `README.txt`. A listed object missing from the blob tree SHALL fail the backup with status 3 and `status: "incomplete"`.

#### Scenario: Incremental blob copy

- **WHEN** a second backup runs after 10 new files were uploaded
- **THEN** only the 10 new objects and the changed manifests are copied

#### Scenario: Missing object

- **WHEN** a blob row is `present` in the snapshot but its object is absent from `blobs.path`
- **THEN** the backup fails with status 3 naming the household and the hash, and no manifest says `complete`

#### Scenario: Referenced mode

- **WHEN** a backup runs without `--with-blobs`
- **THEN** the manifest has `blobs.mode: "referenced"` and a `valid_for_restore_until` timestamp

#### Scenario: Blobs written during the backup

- **WHEN** a client uploads a file after the snapshot was exported
- **THEN** that file is not in the backup and the backup is still complete and consistent

### Requirement: The master key is part of a backup only on request

`stube backup create --include-key` SHALL copy `master.key` into the set with mode `0600` and print a warning that the set now contains everything needed to read sealed data and its destination must be encrypted. By default the key is not copied; the manifest holds only fingerprints. Restoring SHALL need the key either already in place or supplied with `--key-file`.

#### Scenario: Default backup has no key

- **WHEN** `stube backup create` runs without `--include-key`
- **THEN** the set contains no file with key material

#### Scenario: Included key

- **WHEN** `--include-key` is given
- **THEN** `<set>/master.key` exists with mode `0600` and the command prints the warning

### Requirement: Backup sets are private to the process user

The `backups` directory, every set directory and every file in a set SHALL be created with modes `0700` and `0600` and owned by the process user, because a set holds every household's data. Neither the server nor any REST or MCP endpoint SHALL start, trigger, download or delete a backup. The admin status endpoint reads only the database report.

#### Scenario: Modes

- **WHEN** a backup completes
- **THEN** the set directory has mode `0700` and `database.dump` and `manifest.json` have mode `0600`

#### Scenario: No remote trigger

- **WHEN** the OpenAPI document and the MCP tool list are searched
- **THEN** no operation creates, downloads or deletes a backup set

### Requirement: Scheduled backups run in a separate low-privilege container

`stube backup schedule` SHALL run as a loop in the `backup` service holding only the `stube_backup` credential. At start and then every `[backup] schedule` interval (default `24h`, `off` disables) it SHALL create a `scheduled` set when the newest one is older than the interval, and prune `scheduled` sets beyond `[backup] keep` (default 7). It SHALL write a heartbeat for `stube backup healthcheck` and retry a failed run after 15 minutes with exponential backoff capped at 6 hours.

#### Scenario: Restart does not cause a second backup

- **WHEN** the container restarts 2 hours after a scheduled backup and the interval is 24 hours
- **THEN** no new set is created until 22 hours later

#### Scenario: Retention

- **WHEN** 8 `scheduled` sets exist and `keep` is 7
- **THEN** the oldest is removed and no `pre-upgrade` or `manual` set is touched

#### Scenario: Never the last complete set

- **WHEN** `keep` is 1 and the newest `scheduled` set is incomplete
- **THEN** the newest complete set is kept

#### Scenario: Failure is visible

- **WHEN** the destination is unavailable and the database is reachable
- **THEN** the scheduler logs the error, retries later, and `GET /api/v1/system/backup` shows that the attempt failed and when the last good backup ended

#### Scenario: The database is unavailable throughout the attempt

- **WHEN** the scheduler cannot connect to make the dump or record the failure
- **THEN** it logs both failures and retries later
- **AND** after database recovery the report retains the last recorded attempt until another attempt can be recorded

### Requirement: Backups can be verified, shallowly and deeply

`stube backup verify <set>` SHALL check the manifest, the dump checksum, that `pg_restore --list` reads the dump, and (when blobs are included) that every listed object exists with the recorded size. `--deep` SHALL additionally create a scratch database with the administrator credential, restore the set into it, run the server's invariant check and row-count comparison against the manifest, and drop the scratch database even on failure.

#### Scenario: Provisioning loses a response

- **WHEN** the administrator connection drops during database or role creation
- **THEN** cleanup waits for that session to finish before checking for scratch resources, or reports incomplete cleanup on timeout

#### Scenario: Verification cannot finish

- **WHEN** the archive utility cannot start or times out
- **THEN** verification reports an operational failure separately from an unreadable archive
- **AND** if scratch cleanup fails, the operator sees the scratch name alongside any verification error

#### Scenario: Isolate the instance login

- **WHEN** a deep verification restores a dump and compares its inventory
- **THEN** it uses a unique disposable login without membership in the application role and removes it on success or failure

#### Scenario: Shallow verify detects corruption

- **WHEN** one byte of `database.dump` is changed
- **THEN** `stube backup verify` exits 3 naming the checksum mismatch

#### Scenario: Deep verify

- **WHEN** `stube backup verify --deep` runs on a good set
- **THEN** it exits 0, the scratch database no longer exists, and the instance's own database was not touched

#### Scenario: Deep verify cleans up on failure

- **WHEN** the restore into the scratch database fails
- **THEN** the scratch database is dropped and the exit status is non-zero

### Requirement: Restore refuses unsafe preconditions before changing anything

`stube restore --from <set>` SHALL refuse, with exit status 2 and no change, when the application role has any session, when the target database holds any table outside the extension (unless `--replace-existing --confirm <database name>` is given, which drops the `core` and `m_*` schemas first), or when the key in `<keys>/master.key` does not hold the manifest's highest key version with the recorded fingerprint. `--key-file` SHALL install a key with mode `0600` only when no key file exists.

#### Scenario: Wrong key

- **WHEN** the key file holds a valid key whose fingerprint differs from the manifest's
- **THEN** `stube restore` exits 2 naming `server.master_key_file` before touching the database

#### Scenario: Key missing

- **WHEN** no key file exists and no `--key-file` is given
- **THEN** `stube restore` exits 2 stating that the key must be supplied and that the set does not contain it unless it was made with `--include-key`

#### Scenario: Server running

- **WHEN** the application role has an open session
- **THEN** `stube restore` exits 2 naming the session count and asking to stop the stack

#### Scenario: Non-empty target

- **WHEN** the database already holds `core.households` rows and no `--replace-existing` is given
- **THEN** `stube restore` exits 2 and changes nothing

#### Scenario: Replace requires the name

- **WHEN** `--replace-existing --confirm wrong` is given
- **THEN** `stube restore` exits 2 and changes nothing

### Requirement: A second restore says what is in the way

When a key file exists, `--key-file` is given and the database or the blob tree holds data, `stube restore` SHALL exit 2 without changing anything, saying that the server already holds data, that the saved key is not the problem and how to start over.

#### Scenario: A second try

- **WHEN** `stube restore --key-file` runs again after a try that wrote the key
- **THEN** it exits 2 saying the server already holds data, not that the key is wrong, and nothing changes

### Requirement: Restore refuses a set from a newer server

`stube restore` SHALL refuse, with exit status 2 and before connecting to the database, a set whose dump records a migration, or a module, that the server does not have. It SHALL read this from the dump, so that sets of every age are covered. It SHALL name the version that made the set and the server's own when they differ, and otherwise say that a newer build made the set.

#### Scenario: Set from a newer server

- **WHEN** the set's database records a migration, or a module, that this server does not have
- **THEN** `stube restore` exits 2 saying the backup is from a newer server and to update this one, and the database, key and data directory are untouched

### Requirement: Restore rebuilds the database and blobs and verifies them

After its preconditions pass, `stube restore` SHALL provision, restore the dump with `pg_restore --no-owner --exit-on-error --single-transaction` as the provisioned application role, copy `blobs/` back unless `--no-blobs`, run the startup invariant check and verify every `present` blob row has an object of the recorded size. It SHALL exit 0 only when every step passed, and 3 when blob verification found gaps.

#### Scenario: Restore into a new instance

- **WHEN** a set with blobs and the matching key are restored into a fresh stack
- **THEN** the server starts, the setup page answers 404 (an admin exists), the first household's files download with the original bytes, and sealed values (a TOTP secret, an upstream client secret) still open

#### Scenario: Roll-back set with missing blobs

- **WHEN** the set was made without blobs and `blobs.gc_grace` has passed
- **THEN** `stube restore` completes the database restore, reports the missing blobs, and exits 3

#### Scenario: Failure rolls back

- **WHEN** `pg_restore` fails halfway
- **THEN** the single transaction rolls back and the database is as before the restore

#### Scenario: Restored ownership

- **WHEN** a restore completed
- **THEN** every table in `core` and `m_*` is owned by `stube`, row-level security is enabled and forced, and the server's startup role and policy checks pass

### Requirement: A restore invalidates every earlier sync position

Before it reports success `stube restore` SHALL give every household an ACL epoch no server can have issued, so every earlier sync state answers 410. It SHALL mark the database before loading data and remove the mark as its very last step, with the new epochs, after the files and any new key are in place and synced; the server SHALL refuse to start on a marked database.

#### Scenario: States from before the restore

- **WHEN** a client presents a state issued before the backup, after it, or after a permission change on the old server
- **THEN** the answer is 410, also once the restored server has made more changes than the old one

#### Scenario: A restore that stopped

- **WHEN** a restore stops or fails after loading data and before its last step, such as while placing the files or writing the key
- **THEN** the server refuses to start and says to begin again with empty volumes

### Requirement: A restore is visible to signed-in clients

Each restore SHALL add an entry with a new id and the time the restored backup was taken to a list in the restored database, and every household of `GET /api/v1/me/households` SHALL carry the list as `restores`, oldest first, or `null` when the instance was never restored. The list SHALL NOT be a setting, and SHALL survive later backups and restores.

#### Scenario: The same backup restored twice

- **WHEN** a backup is restored, and later the same backup is restored again into empty volumes
- **THEN** `restores` holds one entry, with an id the first restore did not give
- **AND** a client therefore acts on an id it has not seen, never on the number of entries, and accepts that an id it saw is gone

#### Scenario: A backup taken after a restore

- **WHEN** a backup taken on a restored instance is restored
- **THEN** `restores` holds the earlier entry and, after it, a new one with a different id

#### Scenario: A household session

- **WHEN** a household-scoped transaction or the settings store addresses the list
- **THEN** it can neither read it as a setting nor change it

### Requirement: A restore never gives a version number twice

A version number that a client sends back as a precondition SHALL be raised with `core.next_version(n)`: `n + 1`, or the floor when that is higher. The floor SHALL be 0 until a restore records its time in microseconds, in the same transaction as the ACL epochs. Every process SHALL raise the floor to the recorded one before it serves or runs a job, SHALL NOT lower it, and SHALL NOT start when it cannot. Restored numbers SHALL stay as they are.

#### Scenario: A change after a restore

- **WHEN** a counter is raised after a restore
- **THEN** the new number is above any number the instance gave before the restore

#### Scenario: A client's copy from before the restore

- **WHEN** a client sends the `ETag` it got after the backup was taken, for a file, a path or an album that has since been written again
- **THEN** the write is refused with `precondition-failed`

#### Scenario: Never restored

- **WHEN** a counter is raised on an instance that was never restored
- **THEN** the new number is one more than the old

### Requirement: Backup and restore tools use no command-line secrets

`pg_dump`, `pg_restore` and `pg_isready` SHALL receive credentials through a temporary `PGPASSFILE` with mode `0600` that is removed on exit, never on the command line or in the environment of the child process, and their output SHALL be scrubbed of any connection URL before logging.

#### Scenario: Process listing

- **WHEN** `ps` is read while a backup runs
- **THEN** no argument or environment entry of `pg_dump` contains a password

### Requirement: ZFS snapshots are the primary TrueNAS backup and have rules

`docs/operations/backup.md` SHALL state for TrueNAS: take a recursive periodic snapshot of the dataset containing the `db`, `data` and `keys` storage (the app's dataset when they are ix_volumes, otherwise their common parent); never snapshot only some of them; to restore, stop the app, roll back every dataset to the same snapshot and start the app. PostgreSQL data and WAL stay in the one `db` volume, so a snapshot is crash-consistent.

#### Scenario: Documented layout

- **WHEN** the TrueNAS app is installed with defaults
- **THEN** `db`, `data` and `keys` are ix_volumes of one app dataset, so one recursive snapshot of it satisfies the rules

#### Scenario: Snapshots of mismatched times

- **WHEN** the docs are searched for guidance on restoring only the database dataset from a different snapshot than the blob dataset
- **THEN** they say it is unsupported unless the blobs are newer than the database snapshot, in which case the extra objects become orphans that scrub removes

### Requirement: The snapshot guidance states its consistency reasoning

`docs/operations/backup.md` SHALL state that a snapshot taken while the app runs is crash-consistent because PostgreSQL replays its WAL; that blob objects are immutable, so a blob snapshot taken no earlier than the database snapshot (and within `blobs.gc_grace` of it) lacks no referenced object; and that logical backups complement snapshots and are the way to restore on another machine or PostgreSQL major.

#### Scenario: Reasoning present

- **WHEN** the backup document is read
- **THEN** it contains the crash-consistency statement, the blob immutability statement with the `gc_grace` bound, and the cross-machine restore statement

### Requirement: What a backup does not cover is stated

The documentation SHALL state that backups exclude external storage mounts (the household's own files, mounted read-only), the model files in `models` (re-downloaded and checksum-verified by `ml-models`), the geographic datasets in `data/photos` (re-downloaded by `geo-data`), and the staging and scratch directories, and that derived data (thumbnails, previews, transcodes, embeddings) is included in v1 because it lives in the database and the blob tree.

#### Scenario: Restore without models

- **WHEN** an instance is restored onto a host with an empty `models` volume
- **THEN** `ml-models` downloads and verifies the models and `ml` becomes healthy, and no model file was needed from the backup

### Requirement: A portable recovery drill uses only a clean target

The Compose recovery command SHALL accept only a provisioned, idle, empty
target and an empty blob destination. It SHALL validate the independently
supplied key and all payloads before writing to the replacement. It SHALL
never remove an existing database or blob tree.

#### Scenario: Destination already contains originals

- **WHEN** the administrator requests portable recovery over existing files
- **THEN** restore refuses with status 2 and preserves those files

#### Scenario: Household credentials cannot restore

- **WHEN** only a household login is available
- **THEN** no REST or MCP operation permits recovery and the offline command requires the operator credentials

### Requirement: Scheduled portable backups require a marked destination

The Compose scheduler SHALL include local blobs, require a pre-existing
.stube-backup marker on the configured destination, log the verified set
path, and fail health checks on destination loss. It SHALL describe how
to reconnect and retry without creating an alternate local directory.

#### Scenario: Destination disconnected

- **WHEN** the administrator disconnects the marked destination
- **THEN** the next tick reports the missing destination and retry command, and publishes no local backup

#### Scenario: Retry after reconnecting

- **WHEN** the administrator remounts the destination and restarts the backup service
- **THEN** a due backup runs, and the log identifies the verified set

### Requirement: Read recovery guidance without leaving Stube

Web Admin and Hub Settings SHALL show a current instance admin the last success, full destination, failure, stopped schedule or absent record and offer a fresh read. They SHALL distinguish a recorded success from a verified copy and describe offline recovery without requesting a key or running host commands.

#### Scenario: Check again after a repair

- **WHEN** an instance admin refreshes in either client after reconnecting storage
- **THEN** the panel uses the new report and offers the steps for checking a trusted set on an empty replacement
- **AND** a refusal clears the previous report and guidance, including the web shell notice. Both guides warn about restored credentials and require keeping the replacement offline after any failure
