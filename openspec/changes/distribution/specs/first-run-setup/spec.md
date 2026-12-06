# Spec Delta: first-run-setup

## Purpose

Defines what happens between "the containers exist" and "the first administrator is signed in and has saved the master key": database provisioning with credentials the server never holds, generated passwords, master key creation, the setup token, and the key-backup acknowledgement.

## ADDED Requirements

### Requirement: Provisioning creates least-privilege database roles

`stube upgrade` SHALL connect with the administrator credential (`[ops]`) and, idempotently, create the login role `stube` (`NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE`) owning the database `stube`, and the login role `stube_backup` (`NOSUPERUSER BYPASSRLS`, member of `pg_read_all_data`, no `CREATE`). It SHALL `REVOKE TEMP ON DATABASE stube FROM PUBLIC`.

#### Scenario: Fresh database

- **WHEN** `stube upgrade` runs against a new PostgreSQL 17 database created by the image
- **THEN** roles `stube` and `stube_backup` exist, `stube` is not a member of any superuser or `BYPASSRLS` role, `TEMP` is revoked from `PUBLIC`, `vector` is installed, and the server's startup role check (core-foundation) passes

#### Scenario: Second run changes nothing

- **WHEN** `stube upgrade` runs again with nothing pending
- **THEN** no role, grant or extension changes, and the exit status is 0

#### Scenario: Database too old

- **WHEN** the database server is PostgreSQL 15
- **THEN** `stube upgrade` exits non-zero naming the version and the minimum 16

#### Scenario: pgvector missing

- **WHEN** the database image lacks pgvector
- **THEN** `stube upgrade` exits non-zero naming `vector` and stating that a pgvector-enabled image is required

#### Scenario: Backup role cannot write

- **WHEN** a session as `stube_backup` runs `CREATE TABLE x (a int)` or `DELETE FROM core.households`
- **THEN** PostgreSQL rejects both with `permission denied`

### Requirement: Provisioning installs and updates the vector extension and checks the server

`stube upgrade` SHALL create the extension `vector` in the database and run `ALTER EXTENSION vector UPDATE` when the installed version is older than the available one. It SHALL refuse a PostgreSQL major version below 16 and a server without the pgvector control file, naming the missing piece.

#### Scenario: Extension updated

- **WHEN** the database image ships a newer pgvector than the installed extension
- **THEN** `stube upgrade` updates the extension and the server's startup checks pass

### Requirement: Database credentials are generated and live in the keys volume

When `<keys>/db/app.url` or `<keys>/db/backup.url` is missing, or its role does not authenticate, `stube upgrade` SHALL generate a random password (32 bytes, URL-safe), set it on the role and write the connection URL atomically with mode `0400`. The server SHALL read `database.url` from `app.url` through `STUBE_DATABASE__URL_FILE`; the operator never types these passwords.

#### Scenario: Lost credential files

- **WHEN** the `keys/db` directory is empty but the roles exist
- **THEN** `stube upgrade` resets both role passwords, writes new files, and the server starts

#### Scenario: Passwords not logged

- **WHEN** `stube upgrade` runs at `debug` level
- **THEN** no log line contains either password or a URL userinfo

#### Scenario: File mode

- **WHEN** the files are written
- **THEN** their mode is `0400` and their owner is the process user

### Requirement: The ML worker token is generated with the database credentials

When `<keys>/ml/token` is missing or shorter than 32 bytes, `stube upgrade` SHALL write 32 random bytes as hex atomically with mode `0400`, owned by the process user. It SHALL never replace a valid token. The server and the worker SHALL read it through `STUBE_MODULES__PHOTOS__ML_TOKEN_FILE` and `STUBE_ML_TOKEN_FILE`; no environment variable SHALL hold its value.

#### Scenario: First start

- **WHEN** `stube upgrade` runs on empty volumes
- **THEN** `<keys>/ml/token` exists with 64 hex characters and mode `0400`

#### Scenario: Existing token kept

- **WHEN** `stube upgrade` runs again
- **THEN** the token file is unchanged

### Requirement: Generated credentials stay out of logs and the network edge

The connection URL SHALL use the service host `db` and need no TLS inside the internal network. No generated password SHALL appear in a log line, an environment variable or a process argument.

#### Scenario: Environment

- **WHEN** the environment of the `stube` container is read
- **THEN** it holds the path of `app.url` and no password

### Requirement: The server refuses the administrator credential

`stube serve` and `stube worker` SHALL refuse to start when `ops.admin_password` (or its `_FILE` form) or `ops.admin_user` is set, naming the key and stating the administrator credential must not reach the server process.

#### Scenario: Misconfigured server

- **WHEN** `STUBE_OPS__ADMIN_PASSWORD_FILE` is set on the `stube` container
- **THEN** startup fails before any listener binds, naming `ops.admin_password`

### Requirement: The master key is created on first start in its own volume

On first start the server creates the master key as core-foundation specifies, at `<keys>/master.key`. The stack SHALL mount `/keys` as its own volume, so that a database backup, a blob backup or a ZFS snapshot of the data does not contain the key.

#### Scenario: First start creates the key

- **WHEN** the server starts with an empty `/keys`
- **THEN** `/keys/master.key` exists with mode `0600` and its path, not its content, is logged

#### Scenario: Key file missing after data exists

- **WHEN** `/keys/master.key` is deleted and the database holds sealed data
- **THEN** the server refuses to start with the core-foundation error naming `server.master_key_file`, and `stube key print` exits non-zero without output

### Requirement: Key commands let the operator copy and check the key

`stube key print` SHALL write the key file to standard output for a password manager. `stube key fingerprint` SHALL print `v<version>:<16 hex>` per version. `stube key verify <file>` SHALL report whether a copy matches the recorded key checks. None of them SHALL write key material to a log.

#### Scenario: Fingerprint

- **WHEN** `stube key fingerprint` runs against an instance with key versions 1 and 2
- **THEN** it prints one line per version, derived from the recorded key checks and not from the key bytes

#### Scenario: Verify a copy

- **WHEN** `stube key verify /tmp/copy` runs on a copy of the current key file
- **THEN** it exits 0, and on a file whose key differs it exits 1 naming the version that mismatched

### Requirement: The operator can preset the setup token

`[identity] setup_token` (secret, `_FILE` supported) MAY hold a one-time setup token of at least 22 URL-safe characters. When set and no instance admin exists, identity SHALL use it instead of generating one, SHALL still log the setup URL (with the token replaced by `…` in the log line) and SHALL ignore the value once setup completed. Shorter values SHALL abort startup naming `identity.setup_token`. This amends identity's first-run bootstrap requirement.

#### Scenario: Preset token

- **WHEN** `STUBE_IDENTITY__SETUP_TOKEN` holds a 32-character token and no admin exists
- **THEN** `/setup?token=<that token>` renders the setup form and the log shows the setup URL without the token

#### Scenario: Short token

- **WHEN** the configured token has 12 characters
- **THEN** startup fails naming `identity.setup_token` and the minimum length

#### Scenario: After setup

- **WHEN** setup completed and the variable is still set
- **THEN** `/setup` answers 404 and the value is not used anywhere

### Requirement: The key backup acknowledgement is recorded per key fingerprint

The instance SHALL keep a single record in `core.instance_state` (key `key_backup`) holding the acknowledged key fingerprint, the time and the acknowledging account. The key is "backed up" only while the recorded fingerprint equals the fingerprint of the highest key version in the file. While it is not, the server SHALL log a warning at every start naming the key file path, and `GET /api/v1/admin/system` SHALL report `key.backup.acknowledged: false`.

#### Scenario: Fresh instance

- **WHEN** setup has just completed
- **THEN** `GET /api/v1/admin/system` returns `key.backup.acknowledged: false` and the server log has the warning

#### Scenario: Rotation resets it

- **WHEN** the operator adds key version 2 and restarts after the key had been acknowledged at version 1
- **THEN** `key.backup.acknowledged` is `false` again and `key.versions` lists both fingerprints

### Requirement: Instance admins read the system status

`GET /api/v1/admin/system` SHALL require the `instance:admin` scope and SHALL NOT require a household. It SHALL return the server and contract versions, the database major and pgvector versions, applied and pending migration counts, the key versions with fingerprints and the backup acknowledgement, the latest pre-upgrade and scheduled backup summaries, `rollback_window_ends_at` and whether setup is complete. It SHALL contain no key material, credential or household data.

#### Scenario: Instance admin reads status

- **WHEN** an instance admin calls `GET /api/v1/admin/system`
- **THEN** the response is 200 and the body has `version`, `key.versions[].fingerprint`, `key.backup.acknowledged`, `migrations.pending` and `backups`

#### Scenario: Household admin is refused

- **WHEN** an owner of a household with a token carrying `core:admin` but not `instance:admin` calls it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Member is refused

- **WHEN** a household member calls it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: No token

- **WHEN** a request without credentials calls it
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Link principal

- **WHEN** a share-link principal calls it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Backup directory unreadable

- **WHEN** `/backups` is not mounted
- **THEN** the response is 200 with `backups.directory_readable: false` and no backup entries

#### Scenario: No secret in the body

- **WHEN** the response is searched for the key file contents, the database URL and any password
- **THEN** none appears

### Requirement: Instance admins acknowledge the key backup

`POST /api/v1/admin/system/key-backup-acknowledgement` with `{"fingerprint": "v1:<16 hex>"}` SHALL require `instance:admin` and recent authentication (step-up), SHALL record the acknowledgement when the fingerprint equals the current highest-version fingerprint, and SHALL be idempotent: the same request with the same `Idempotency-Key` or the same fingerprint again returns the stored state. A fingerprint that does not equal the current one SHALL be rejected.

#### Scenario: Acknowledge

- **WHEN** an instance admin with recent authentication posts the current fingerprint
- **THEN** the response is 200 with `acknowledged: true`, `acknowledged_at` and the fingerprint, and `GET /api/v1/admin/system` reports it acknowledged

#### Scenario: Retried with the same Idempotency-Key

- **WHEN** the client repeats the request with the same `Idempotency-Key` after losing the response
- **THEN** it receives the stored 200 and the `acknowledged_at` is unchanged

#### Scenario: Stale fingerprint

- **WHEN** the posted fingerprint belongs to a retired key version
- **THEN** the response is 409 with problem type `urn:stube:problem:conflict` and nothing is recorded

#### Scenario: Malformed fingerprint

- **WHEN** the body is `{"fingerprint": "abc"}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer `/fingerprint`

#### Scenario: Stale authentication

- **WHEN** the token's `auth_time` is older than the step-up window
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required` and nothing is recorded

#### Scenario: Household admin is refused

- **WHEN** a token with `core:admin` but not `instance:admin` posts
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing is recorded

### Requirement: The system endpoints are REST-only

The two system endpoints SHALL NOT be exposed as MCP tools. `instance:admin` is never granted to MCP clients, and a tool would add a path to instance administration that confirmation cannot protect against a malicious client.

#### Scenario: Tool listing

- **WHEN** an MCP client lists tools
- **THEN** no tool reads the system status or acknowledges the key backup

### Requirement: First run is documented as one checklist

`docs/operations/first-run.md` SHALL list, in order: set the public URL behind HTTPS, start the stack, read the setup URL from the logs (or use the preset token), create the administrator, sign in, copy the master key with `stube key print` into a password manager, run `stube key verify` on the copy, acknowledge in the Admin app, take a first backup. A smoke-test scenario SHALL follow the same steps.

#### Scenario: Checklist matches the smoke test

- **WHEN** the smoke test runs the first-run scenario
- **THEN** it performs the documented steps in the documented order and fails when one is skipped
