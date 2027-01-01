# Design: distribution

## Context

See proposal.md for motivation. `stube` today is one binary with `/healthz` and `/.well-known/stube`; the eight core changes add PostgreSQL, a master key, migrations, a blob tree, jobs and more, and the MVP brief adds Files, Photos, Music, the `stube-ml` worker and a TrueNAS SCALE app as the target. This change is the operations layer: build, ship, install, first run, upgrade, back up, restore, test.

Facts this design rests on, from the core changes:

- The server's database role must not be a superuser, hold `BYPASSRLS` or hold `TEMP`; every table has forced row-level security (core-foundation D5). `CREATE EXTENSION vector` needs a superuser: pgvector's `vector.control` has no `trusted` line.
- Migrations are forward-only and schema-only; "rollback = restore the pre-upgrade backup and start the previous binary"; the binary refuses a database with migrations it does not know (D6). Destructive changes use expand/contract across two releases.
- The master key lives in `server.master_key_file` (mode `0600`), versions rotate, startup refuses when sealed data exists and the file is missing (D10). "Back up the key file separately from the database."
- `server.public_url` must be `https` unless loopback (configuration spec). Configuration is `STUBE_*` environment variables plus an optional TOML file; secrets accept `_FILE`.
- Blobs are immutable, content-addressed objects below `blobs.path`, with `blobs.staging_dir` on the same file system; GC deletes an object `blobs.gc_grace` (7 days) after its last reference was released (blob-storage D2, D3, D6).
- Identity writes a setup token and logs the `/setup` URL while no instance admin exists (identity, first-run bootstrap). `instance:admin` tokens carry no household and are never issued to MCP clients.
- `stube worker --queues` exists for scale-out (jobs-and-events D7); the default is in-process jobs.

Facts about TrueNAS, from official sources read on 2026-12-06 (list at the end):

- Apps run on Docker Compose since 24.10; the catalog (`github.com/truenas/apps`, directory `ix-dev/<train>/<app>/`) renders a Jinja template with a Python library into a Compose project. The community train accepts new apps by pull request; 25.x offers no way to add a third-party catalog (the official repository and branch are hard-coded in the middleware, and the catalog API only selects trains). Custom Apps (Install via YAML) accept any Compose file with only syntax validation.
- An app upgrade stops the app, takes a recursive snapshot of the app's `ix_volumes` dataset, recreates the containers in dependency order and keeps the snapshot for rollback. Host-path snapshots are opt-in. The only pre-upgrade hook is a user-answer migration (`app_migrations.yaml`); there is no hook for scripts.
- The library's Postgres helper accepts a fixed list of images that includes `pgvector/pgvector`, caps the major at 18, and adds an upgrade helper container. It always sets the container command. Helper containers (`perms`) run as root with three capabilities and exit; other containers depend on them with `service_completed_successfully`.
- Library defaults: `cap_drop: [ALL]`, `no-new-privileges`, default user 568:568, `platform: linux/amd64` on every container, read-only root only on request, restart `unless-stopped`.

## Goals / Non-Goals

**Goals:**

- A family admin installs Stube on TrueNAS answering a handful of questions, and a Docker user does the same with one Compose file; both get the same stack.
- No path migrates existing data without a verified backup, and no path loses the master key unnoticed.
- Every published image is traceable to a workflow run and carries an SBOM and provenance.
- Backup and restore are tested, not described.
- Everything is verifiable locally by the `verify` skill, and in CI.

**Non-Goals:** see proposal.md. In particular: no new product feature, no Kubernetes, no HA, no TLS in the TrueNAS app, no GPU.

## Decisions

### D1. Topology

```
            frontend (egress)                     backend (internal: true, no egress)
 host:8080 ───────► stube ◄──────────────────────┬──► db  (pgvector/pgvector, pg17)
                      │ also on backend           ├──► ml  (stube-ml)            ◄── models (ro)
                                                  ├──► upgrade   (one-shot)
                                                  └──► backup    (sidecar)
 fetch (egress) ───► ml-models (one-shot)  ──► models (rw)
 fetch (egress) ───► geo-data  (one-shot)  ──► data/photos (rw)
```

| service     | image                      | runs                    | lifetime | credentials it holds                         |
| ----------- | -------------------------- | ----------------------- | -------- | -------------------------------------------- |
| `db`        | pgvector/pgvector (digest) | postgres                | long     | superuser password (file)                    |
| `upgrade`   | stube                      | `stube upgrade`         | one-shot | admin password; writes `app.url`, `backup.url`, `ml/token` |
| `stube`     | stube                      | `stube serve`           | long     | `app.url`, `ml/token` (read-only) |
| `ml-models` | stube-ml                   | `stube-ml fetch-models`, models from `STUBE_ML_MODELS` | one-shot | none |
| `geo-data`  | stube                      | `stube data fetch`      | one-shot | none |
| `ml`        | stube-ml                   | `stube-ml serve`        | long     | `ml/token` (read-only) |
| `backup`    | stube                      | `stube backup schedule` | long     | `backup.url` only                            |

Volumes: `db` (`/var/lib/postgresql/data`), `data` (`/data`: `blobs/`, `staging/`, `scratch/`, `setup-token`), `keys` (`/keys`: `master.key`, `db/app.url`, `db/backup.url`, `ml/token`), `backups` (`/backups`), `models` (`/models`). Two decisions follow from the core:

- `blobs.path` and `blobs.staging_dir` share the `data` volume because blob-storage publishes by `rename`.
- `master.key` is in its own volume so that a snapshot or replica of `data` or `db` does not silently carry it ("back up the key separately"), and so the TrueNAS app can recommend a different dataset for it. The generated database credentials sit next to it because losing them is recoverable (re-provision resets them) and keeping them out of `db` means a database backup contains no credential.

The ML bearer token (`ml/token`, 32 random bytes, hex, mode `0400`) is generated by `stube upgrade` next to the database credentials, always, so switching "Photo intelligence" on later needs no extra step. `stube` mounts `/keys` whole (it already holds `master.key` there); `ml` must not see `master.key`, so Compose mounts only the `ml` subdirectory (`volume: {subpath: ml}`, Compose Specification, read-only) at `/run/ml`. The TrueNAS library's storage helpers expose no subpath; if the pinned library cannot express it, the template mounts a sixth `ix_volume` for `ml/` and `stube upgrade` writes the token to both (task 15.3 records the outcome). `geo-data` mounts `data` with `subpath: photos` for the same reason: it must not see `blobs/`.

The server runs every job queue in-process. `stube worker` is not part of the stack (non-goal); adding a `worker` service later is a new service entry with the same image and `STUBE_JOBS__QUEUES__<q>__RUN_IN=worker` for the server.

### D2. Images

**Server** (`server/Dockerfile`, three stages):

1. `web`: Node LTS image (digest-pinned) runs client-architecture's single build entry (`make web`, client-architecture group 1) with `STUBE_WEB_REQUIRED=1` set, so a missing or broken bundle fails the build instead of shipping `built: false` bundles, and leaves the shell and module bundles where the crates embed them.
2. `build`: Rust image at the `rust-toolchain.toml` version, `cargo install cargo-auditable --locked` at a pinned version, `cargo auditable build --release --locked -p stube` with the first-party module features, strip. The dependencies are compiled first, in a layer of their own, from the manifests and the lock file with every source emptied; only builds of `main` write the build cache, and pull requests read it.
3. `runtime`: `debian:trixie-slim` (digest) plus the packages in `deploy/image/runtime-packages.txt` plus `postgresql-client-17` (Debian trixie packages PostgreSQL 17; a later major would use the PGDG repository with a pinned signing key, and `make deploy-check` asserts the tool major equals the `versions.toml` database major). `useradd -u 10001`, directories `/data /keys /backups /models` created owned by it, `USER 10001:10001`, `ENTRYPOINT ["stube"]`, `CMD ["serve"]`, `/licenses/*`.

The image sets container-appropriate defaults as `ENV` (`STUBE_SERVER__LISTEN=0.0.0.0:8080`, `STUBE_SERVER__DATA_DIR=/data`, `STUBE_SERVER__MASTER_KEY_FILE=/keys/master.key`, `STUBE_BLOBS__PATH=/data/blobs`, `STUBE_BLOBS__STAGING_DIR=/data/staging`, `STUBE_BACKUP__DIR=/backups`, `STUBE_OBSERVABILITY__ADMIN_LISTEN=0.0.0.0:9464`, `STUBE_OBSERVABILITY__LOG_FORMAT=json`, `STUBE_OPS__SECRETS_DIR=/keys/db`, `STUBE_SOURCE_URL`); Compose and TrueNAS set only what is deployment-specific. The Dockerfile defines no `HEALTHCHECK`: the one-shots would inherit it. The admin listener binds all container interfaces because only the internal network reaches it.

Until the sections exist, the image sets only the `ENV` keys the server registers (unknown keys fail startup): `STUBE_BLOBS__*` arrive with blob-storage's `[blobs]`, `STUBE_BACKUP__DIR` and `STUBE_OPS__SECRETS_DIR` with task 1.3. The image has no `CMD` until task 1.2 adds the subcommand parser, because today's binary rejects any argument but `--config`; with no argument it serves. `make deploy-check` enforces the runtime package list statically (only the last stage counts) and CI runs it before every image build. `PATH` starts with `/usr/lib/postgresql/<major>/bin`, so `pg_dump` is the versioned binary and not Debian's Perl wrapper. Until client-architecture adds bundling, `make web` only installs the workspace, so the web stage proves the lock file and leaves no bundle to embed.

Why Debian and not distroless or Alpine: the image needs `pg_dump`/`pg_restore` at the database's major, `ffmpeg` and image libraries for modules, and glibc for the Rust build; Debian provides them with signed packages and a known CVE feed. The cost is size, accepted.

**ML worker** (`stube-ml`): photo-intelligence owns the image (its group "Container image": Dockerfile, runtime, lock file) and, per the MVP reconciliation (F4), adopts the contract in the container-images spec: commands `serve`, `fetch-models` and `healthcheck`, endpoints `/healthz`, `/readyz` and `/v1/info` (plus its own `/v1/models`), bearer token on every other route, non-root, no weights in the image, no egress at serve, same version tag as the server. This change owns the wiring: it generates `ml/token`, mounts it into `stube` and `ml`, sets the worker URL and the model profile. CUDA is out of the MVP.

**Database**: `pgvector/pgvector` at a tag of the form `<pgvector>-pg17-trixie` and a digest, in `deploy/image/versions.toml`:

```toml
[database]
image = "pgvector/pgvector"
tag = "0.8.1-pg17-trixie"       # example; the implementer pins the current patch release
digest = "sha256:…"
major = 17
```

Alternatives rejected: (a) our own thin Postgres image: the TrueNAS library only accepts listed repositories, `pgvector/pgvector` is one of them, and republishing buys nothing the digest pin does not; (b) the Immich VectorChord image: not pgvector. PostgreSQL 17 rather than 18: the library allows both; 18 changed the image's data directory layout, and the dump/restore upgrade path in D7 makes a later move cheap. core-foundation's `TestDb` uses a pgvector pg16 image; its tag should follow `versions.toml` (Cross-change need).

Scanning covers the database image too (release-pipeline), and its digest appears in the release notes, but we do not sign it: it is not ours.

### D3. The `stube-ops` crate and the CLI

`server/crates/stube-ops` (`[package.metadata.stube] kind = "core"`) depends on `stube-sdk` and `stube-db`. The `stube` binary parses the CLI (clap derive; `serve` is the default subcommand) and calls into it.

| module      | owns                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------ |
| `config`    | sections `[ops]`, `[backup]`, `[upgrade]`                                                              |
| `provision` | roles, extension, generated credentials (D4)                                                           |
| `state`     | `core.instance_state` store, key fingerprints                                                          |
| `upgrade`   | plan, preflight, the copy before an update (D6)                                                        |
| `backup`    | snapshot export, `pg_dump` driver, blob copy, manifest, retention, scheduler, verify (D7)              |
| `restore`   | preconditions, `pg_restore` driver, blob copy back, verification (D7)                                  |
| `pg`        | child process runner: `PGPASSFILE`, scrubbed output, timeouts                                          |
| `health`    | `stube healthcheck`                                                                                    |
| `rest`      | `GET /api/v1/admin/system`, `POST …/key-backup-acknowledgement` (D8), contributed through `CoreModule` |

New dependencies (justified): `clap` (derive; CLI), `sha2` (already in `stube-db`), `tempfile`, `rand` (already), `walkdir` (blob tree copy), `serde_json`. The crate runs `pg_dump` and friends as child processes with `tokio::process`; it links no libpq.

Configuration sections registered by this crate (unknown keys fail startup, as everywhere):

```toml
[ops]                              # read by upgrade, backup and restore; `serve` rejects admin_*
db_host = "db"
db_port = 5432
db_name = "stube"
admin_user = ""
admin_password = ""                # secret, _FILE supported; never reaches `serve`
secrets_dir = "/keys/db"
[backup]
dir = "/backups"
schedule = "24h"                   # "off" disables the scheduler
keep = 7
with_blobs = false
[upgrade]
require_backup = true
min_free_space_factor = 1.5
keep_pre_upgrade = 3
```

Exit codes: 0 success; 1 failure after validation; 2 invalid configuration or refused precondition; 3 verification found gaps. The Compose `upgrade` one-shot's non-zero exit stops `stube` from starting.

### D4. Provisioning and credentials

`stube upgrade` begins with `provision`, connecting as `ops.admin_user` with `ops.admin_password`. In one transaction per statement group (all idempotent):

```sql
-- roles (passwords set separately, see below)
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'stube') THEN
    CREATE ROLE stube LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE; END IF;
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'stube_backup') THEN
    CREATE ROLE stube_backup LOGIN NOSUPERUSER BYPASSRLS NOCREATEDB NOCREATEROLE; END IF;
END $$;
ALTER ROLE stube_backup SET statement_timeout = 0;
ALTER ROLE stube_backup SET idle_in_transaction_session_timeout = 0;   -- the dump holds a snapshot-exporting transaction
GRANT pg_read_all_data TO stube_backup;
ALTER DATABASE stube OWNER TO stube;
REVOKE TEMP ON DATABASE stube FROM PUBLIC;
REVOKE ALL ON DATABASE stube FROM stube_backup;  GRANT CONNECT ON DATABASE stube TO stube_backup;
CREATE EXTENSION IF NOT EXISTS vector;                                  -- superuser only
-- when pg_available_extensions.default_version > installed_version:
ALTER EXTENSION vector UPDATE;
```

(`DO` is allowed here: this is operator code, not a migration, so the migration lexer does not apply.) Passwords: for each role, if `<secrets_dir>/<app|backup>.url` is missing or a connection with its password fails, generate 32 random bytes (URL-safe base64), `ALTER ROLE … PASSWORD`, and write `postgres://<role>:<password>@<db_host>:<port>/<db_name>?sslmode=disable` to a temporary file in the same directory, `chmod 0400`, `rename`. The statement is sent as a parameterized `ALTER ROLE` through `quote_literal` on the server so the password never appears in a log line; the `pg` module never puts it on a command line. `sslmode=disable` is acceptable because the database lives on an internal network; the URL is a file, so an operator with an external database edits one line.

Checks before any change: `server_version_num` major ≥ 16 and not above the client tools' major; `pg_available_extensions` lists `vector`. Both refusals exit 2 with a message naming the problem.

The server never gets `ops.admin_*`: `stube serve|worker` fails at configuration time if either is non-empty. This is checked in `stube-ops::config`, which `serve` calls before binding anything.

### D5. Schema owned by this change

Migration source `core/ops`, file `0001_instance_state.sql`, forward-only:

```sql
CREATE TABLE core.instance_state (
  key        text PRIMARY KEY CHECK (key IN ('key_backup', 'deployed')),
  value      jsonb NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now());
SELECT core.enable_instance_scope('core.instance_state', ARRAY['SELECT','INSERT','UPDATE']);
```

No `household_id` (instance-wide; core-foundation's invariant check allows `core` tables without one). Values: `key_backup` = `{fingerprint, acknowledged_at, acknowledged_by}`; `deployed` = `{version, at}`. Read and written through `InstanceTx` only. No secret is stored. Rollback: restore the pre-upgrade backup; the table is tiny and never read by older binaries.

CloudEvents emitted or consumed: none. The acknowledgement is an admin action visible in the status endpoint; it is not a domain event.

### D6. Upgrade flow: a copy before the server migrates

The server owns migrations (core-foundation D11). The copy needs the cross-household backup login, which Compose keeps away from the server, so a one-shot that holds it runs first.

```
stube upgrade
 1 plan     ─ applied (source, version) from core.schema_migrations via the backup login;
              embedded newest per source from the binary;  pending = embedded − applied
 2 refuse   ─ the database has a migration the binary lacks → exit 2, no copy
 3 decide   ─ no applied rows, or nothing pending → no copy, exit 0
 4 copy     ─ destination configured (STUBE_BACKUP__DIR): marker present; wait for the
              destination lock (30 min), write a database-only set, read it back, keep the
              newest set of each state (applied-set digest) and only the newest two states
 5 exit     ─ 0; the server then migrates
```

No destination configured: one log line, exit 0. Destination configured but marker missing, full or unreachable: exit 2 before anything changes, so `depends_on: service_completed_successfully` keeps the new server from starting. The data is untouched, but the running server is not necessarily left alone: when the image changes, Compose replaces the server's container before the one-shot has failed (seen with real images), so the server is down until the update is retried or the older image is started again. The documented update therefore runs the step on its own first (`docker compose run --rm --no-deps upgrade`, then `up -d`): the step does not touch the server's container, a failed copy stops there and the old server keeps running (seen with real images, the old server answered throughout); the step then runs a second time inside `up -d`, replacing the first copy of the same state. With a changed image Compose has stopped the old server before it starts that second run (seen in a real update), so the second copy is the one that counts: it holds what was added since the first. No reuse of the first copy; `STUBE_UPGRADE__WITHOUT_COPY=true` turns the stop into a warning. There is no guard in `stube serve`: a home server is never blocked for lack of a copy, and what happened is shown to the administrator instead (the `last_update` member of the backup overview).

`stube upgrade` runs before the server migrates, so it cannot write a database row: it leaves a small JSON record in `update.json` next to the master key file (Compose: `/keys/update.json`, on the `keys` volume both mount) and the server reads it when asked. There is no setting for the path: an older server refuses a configuration key it does not know, so a new key in a newer `compose.yaml` would stop an older image from starting exactly when someone goes back. Both sides already know the master key file, so the record lies beside it. A file needs no schema change, is not carried into a restore as another instance's past, and a record that cannot be read is simply no record. It is not a value of `alert`: shipped apps decode that enum strictly and would fail on a new member, so clients learn `last_update` as an additional member and may promote it to an alert once they all tolerate unknown values. A new `outcome` value is just as strict for a client that decodes it as an enum, so `no_step` is added before the first release, when only this repository's own clients read `last_update`.

Installs that update without the step (the old Compose files with a new image, a single container, a hand-run `docker run`) would otherwise show nothing. The server therefore reads the newest `applied_at` of `core.schema_migrations` before it migrates; if the ledger was not empty and this start applied at least one migration, the step ran for this update only when the record's `at` is later than that earlier `applied_at` (the step runs before the server migrates, so its `at` is later than every earlier migration and earlier than this start's). Otherwise the server writes `no_step`, with `at` the database's own time before it migrated, so the next update, which starts after those migrations, again finds the record older than the newest `applied_at` and does not take it for its step. Both times come from the host's clock (the step's) and the database's, which agree on a Compose host. No backup login and no stop: the server only says so. Migrations commit one by one (each in its own transaction, recorded in it), so a start can apply some and die; the container then restarts without the step, and the newest `applied_at` would be later than the record. The server therefore decides before it migrates, using `require_current` to know that something is pending: it marks a fresh record (a member `in_progress`, which the API does not return), or writes `no_step` with the mark when the step did not run. A marked record is the decision of the start before and is kept; the mark is cleared after a start whose migrations all succeeded, so a later update without the step is not taken for one with it. If the mark cannot be written or cleared, only a log line remains.

The set is database-only (`blobs.mode: "none"`). Going back restores it into an empty database with `stube restore --keep-files`, which leaves the file store alone and lists files whose content is gone. Every run writes a new set, so a retry never stands on an earlier one; sets are kept by state of the applied migrations, because an update that stops half way leaves a new state and the set made before it is the only way back to the old one. Blob clean-up is not changed: it deletes nothing unless `blobs.gc_delete` is set, and the documentation says that setting limits how far back a database-only set can go.

`MIN_UPGRADE_FROM` (skipped-release refusal) is not part of this step and stays in the spec as a later task.

### D7. Backup sets and restore

Layout:

```
<backups>/                         0700
  .lock
  pre-upgrade/ | scheduled/ | manual/
    20261206T031500Z-0.3.0/        0700
      database.dump                0600  pg_dump -Fc
      blobs/v1/…                   0600  (--with-blobs) objects + manifests, same layout as blobs.path
      master.key                   0600  (--include-key only)
      manifest.json                0600  written last, atomically
```

`manifest.json`:

```json
{
  "format": 1,
  "kind": "pre-upgrade",
  "status": "complete",
  "stube_version": "0.3.0",
  "created_at": "2026-12-06T03:15:00Z",
  "postgres_major": 17,
  "applied_set_digest": "…",
  "from_set_digest": "…",
  "to_set_digest": "…",
  "from_version": "0.2.1",
  "database": { "file": "database.dump", "bytes": 123456, "sha256": "…" },
  "blobs": {
    "mode": "referenced",
    "count": 18211,
    "bytes": 912345678,
    "gc_grace": "7d",
    "valid_for_restore_until": "2026-12-13T03:15:00Z"
  },
  "key": {
    "versions": [{ "version": 1, "fingerprint": "v1:3fa9c2d10b7e44a1" }]
  }
}
```

Creating a set (`stube backup create`):

1. Take the `flock`. Create the set directory (`0700`).
2. Connect as `stube_backup`. `BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY; SELECT pg_export_snapshot();` and keep this connection open until the dump finishes.
3. `pg_dump --format=custom --no-owner --no-privileges --exclude-extension=vector --snapshot=<id> --file=database.dump` with the `pg` module's scrubbed environment. `--exclude-extension` (a PostgreSQL 17 client option; the implementer verifies it on the pinned tools, with filtering through `pg_restore --list` and `--use-list` as the fallback) keeps `CREATE EXTENSION` out of the dump: restore creates the extension through provisioning, so restore never needs a superuser to run the dump's statements.
4. With blobs: on a second connection `SET TRANSACTION SNAPSHOT '<id>'` and read `household_id, hash, size` of `core.blobs` where `state = 'present'`; copy each missing object; fail with status 3 if a listed object is absent.
5. Write the checksums, the key fingerprints (from `core.sealing_keys.key_check`: `v<version>:<first 16 hex of SHA-256(key_check)>`; the key bytes are never read) and `manifest.json` last.

Why not the application role: `FORCE ROW LEVEL SECURITY` applies to owners; `pg_dump` runs with `row_security = off`, which makes it fail for a role that would be filtered, and `--enable-row-security` would dump zero rows with no household bound. Why a dedicated role and not the superuser: the sidecar runs all the time and should not hold a credential that can alter data. `pg_read_all_data` plus `BYPASSRLS` can read everything and write nothing.

Blob consistency: a blob listed in the snapshot is referenced at time T. It can only disappear if it was released after T and `gc_grace` has passed; a copy within `gc_grace` of T therefore finds every object. A copy longer than that fails loudly (status 3) instead of producing a quietly incomplete backup.

Restore (`stube restore --from <set>`): order is in the backup-restore spec. Details that need explaining:

- The dump excludes the extension, so restore first runs `provision` (admin), then `pg_restore --role=stube --no-owner --exit-on-error --single-transaction --dbname=stube` as the admin user. `--role` makes `SET ROLE stube` before creating objects, so every table is owned by `stube`; row-level-security statements are post-data entries and run after the data. The administrator is a superuser, so the restore is not filtered by RLS.
- The key check precedes everything: the manifest's highest fingerprint must match `<keys>/master.key`; otherwise exit 2.
- The invariant check (core-foundation D5) runs through `stube-db` as the application role after the restore.
- `--replace-existing --confirm <db>` drops `core` and every `m_*` schema (not the database, so the owner, the extension and the roles stay).

Retention: `scheduled` sets are pruned to `keep` newest complete ones; `pre-upgrade` sets to `keep_pre_upgrade`; `manual` never. An incomplete directory older than one hour is removed.

Scheduler: a loop with a 60-second tick; `last_scheduled` is read from the newest complete `scheduled` manifest, so restarts do not repeat a backup. Heartbeat file `/tmp/backup-heartbeat` touched each tick; `stube backup healthcheck` checks its age (< 2 minutes).

On TrueNAS the primary mechanism is ZFS: `db`, `data`, `keys` as ix_volumes are children of one app dataset, so one recursive snapshot is atomic across them (PostgreSQL's documentation says a file-system snapshot behaves like a crash if data and WAL are in the same snapshot, which `db` guarantees). The logical backups exist for restore on another machine or major and for the pre-upgrade gate.

### D8. Admin system endpoints

Routes contributed by `stube-ops` through `CoreModule`, registered with api-gateway's `RouteMeta`:

| Method, path                                           | scope            | check                                                   | idempotency | tenant              |
| ------------------------------------------------------ | ---------------- | ------------------------------------------------------- | ----------- | ------------------- |
| `GET /api/v1/admin/system`                             | `instance:admin` | instance-admin flag (identity admin guard)              | none        | none (`InstanceTx`) |
| `POST /api/v1/admin/system/key-backup-acknowledgement` | `instance:admin` | flag + step-up (`auth_time` within the identity window) | `Replay`    | none                |

`GET` response (abbreviated):

```json
{
  "version": "0.3.0",
  "contract": "1.0.0",
  "setup_complete": true,
  "database": { "major": 17, "pgvector": "0.8.1" },
  "migrations": { "applied": 41, "pending": 0 },
  "deployed": { "version": "0.3.0", "at": "2026-12-06T03:16:10Z" },
  "upgrade": { "backup_required": true },
  "key": {
    "versions": [{ "version": 1, "fingerprint": "v1:3fa9c2d10b7e44a1" }],
    "backup": {
      "acknowledged": true,
      "acknowledged_at": "…",
      "fingerprint": "v1:3fa9c2d10b7e44a1"
    }
  },
  "rollback_window_ends_at": "2026-12-13T03:15:00Z"
}
```

Fields come from `core.schema_migrations`, `core.instance_state` and `core.sealing_keys`. How the backups went is `GET /api/v1/system/backup` instead, outside `/admin/` so that an instance admin reads it in an ordinary web session, without an admin sign-in; the account's flag decides, and only first-party web and app sessions are admitted (web or Hub user for REST, approved Hub agent for MCP `core_backup_status`, with the transport enforcing the audience). Both use the same live account check and report. Check the live token family. An app family, including a web handoff parent, needs the consumed authorization code for Hub’s claimed HTTPS redirect. Identity retains used codes for the lifetime of their family. This grants no admin scope or host operations. The server has no access to the destination, which may be off the host: `stube backup` records each attempt through `core.record_backup_outcome`, the one thing its read-only login may change, and a restore clears the row. The server also decides the `alert` member, so that every client follows the same rules: the web shell words it, keeps the closed alert, and no other, away for a day in the browser, and asks again every 15 minutes until a 403 says the account is no instance admin. The `backup` member of that answer holds `last_attempt_at`, `last_success_at` and `last_outcome` (`ok`, `full`, `failed`); it is `null` before the first attempt. `POST` body `{"fingerprint": "v1:…"}`; the handler reads the current highest-version fingerprint, compares in constant time, upserts the `key_backup` row in an `InstanceTx`, answers the stored state. Same fingerprint twice is a no-op with the original `acknowledged_at`. Principals: instance admin tokens carry no household, so the handlers never ask for one (the gateway's `household-required` rule is waived for `instance:admin` routes, as identity's admin routes already need).

Problem types (all core registry; no new slug): `validation` 400 (malformed fingerprint, pointer `/fingerprint`), `unauthenticated` 401, `step-up-required` 401, `forbidden` 403 (household admin, member, link principal, MCP-style client without `instance:admin`), `conflict` 409 (stale fingerprint), `not-ready` 503 during startup, `internal` 500.

REST only, no MCP: `instance:admin` is excluded from MCP (mcp-host `mcp-auth`), and an agent-reachable acknowledgement defeats its purpose. The deliberate non-parity is stated in the spec.

Two small additions elsewhere: `stube-ops` adds `links.source` to the discovery document (core-foundation D12 allows core components to add links), and the Admin app (client-architecture) renders the banner and a status panel from these two endpoints.

### D9. Compose

The file in the container-images and compose-deployment specs. Points worth recording:

```yaml
services:
  db:
    image: ${STUBE_DB_IMAGE:-pgvector/pgvector:0.8.1-pg17-trixie@sha256:…}
    environment:
      {
        POSTGRES_USER: stube_admin,
        POSTGRES_DB: stube,
        POSTGRES_PASSWORD_FILE: /run/secrets/db_admin_password,
      }
    secrets: [db_admin_password]
    volumes: [db:/var/lib/postgresql/data]
    healthcheck:
      {
        test: [CMD-SHELL, "pg_isready -U stube_admin -d stube"],
        interval: 10s,
        timeout: 5s,
        retries: 10,
        start_period: 20s,
      }
    stop_signal: SIGINT
    stop_grace_period: 60s
    networks: [backend]
  upgrade:
    image: ${STUBE_IMAGE:-ghcr.io/cedricziel/stube:0.1.0@sha256:…}
    command: [upgrade]
    depends_on: { db: { condition: service_healthy } }
    environment:
      {
        STUBE_OPS__ADMIN_USER: stube_admin,
        STUBE_OPS__ADMIN_PASSWORD_FILE: /run/secrets/db_admin_password,
      }
    healthcheck: { disable: true }
    restart: "no"
    networks: [backend]
  stube:
    command: [serve]
    depends_on: { upgrade: { condition: service_completed_successfully } }
    environment:
      {
        STUBE_SERVER__PUBLIC_URL: "${STUBE_SERVER__PUBLIC_URL:?set the public https URL}",
        STUBE_DATABASE__URL_FILE: /keys/db/app.url,
      }
    healthcheck:
      {
        test: [CMD, stube, healthcheck],
        interval: 15s,
        timeout: 5s,
        retries: 5,
        start_period: 60s,
      }
    stop_grace_period: 40s
    networks: [backend, frontend]
    ports: ["${STUBE_BIND:-127.0.0.1}:${STUBE_PORT:-8080}:8080"]
```

(Abbreviated: the hardening keys are on every Stube service; the ML and backup services follow the same pattern.) `deploy/compose/init.sh` writes `.env` from `.env.example` (generating nothing but the admin secret, which goes to `secrets/db_admin_password`, mode `0644` inside the `0700` directory `secrets/`) and `init.sh --check` validates domain against public URL. A pre-existing external PostgreSQL works if `STUBE_OPS__DB_HOST` points to it and the `db` service is dropped through an override; it is documented, not tested.

Until the `stube-ops` commands exist, the stack (group 13) runs on what `stube serve` offers. `upgrade` runs `deploy/compose/provision.sh` with the image's `psql`: it creates the `stube` role and writes `/keys/db/app.url` (mode `0400`), and groups 3 and 8 replace it with `stube upgrade`. The `stube` health check requests `/readyz` from bash until task 1.4 adds `stube healthcheck`. `backup`, `ml`, `ml-models` and `geo-data` are declared under the Compose profiles `backup`, `ml` and `geo-data` and are off by default (`COMPOSE_PROFILES`) until `stube backup schedule` (group 7), the `stube-ml` image (photo-intelligence group 24) and `stube data fetch` (task 12.4) exist. Their groups make them default services again. The image defaults to `ghcr.io/cedricziel/stube:edge` until the first release fills in a version and digest (task 21.5). The administrator secret is mode `0644` inside the `0700` directory `secrets/`, because Compose bind-mounts file secrets with their host owner, and `upgrade` reads the secret as `10001`. The directory keeps other host users out.

TLS overlay: upstream `caddy` pinned by digest, one `Caddyfile` rendered from `STUBE_DOMAIN`, ACME HTTP-01/TLS-ALPN on 80/443, `reverse_proxy stube:8080`. It sets `STUBE_SERVER__TRUSTED_PROXIES` to the overlay network CIDR so api-gateway reads the client address from `X-Forwarded-For`.

### D10. TrueNAS app

Layout in the repository (copied unchanged into `ix-dev/community/stube/` of `truenas/apps` on submission):

```
deploy/truenas/
  catalog-ref.txt                  # pinned truenas/apps commit used by CI
  parity-exceptions.yaml
  ix-dev/community/stube/
    app.yaml  ix_values.yaml  questions.yaml  README.md
    templates/docker-compose.yaml
    templates/test_values/{basic,external-mounts,smtp,host-paths}-values.yaml
```

`app.yaml` (abbreviated, in the style of the Immich app):

```yaml
name: stube
title: Stube
train: community
version: 1.0.0 # catalog version; bumped on every change to the directory
app_version: 0.1.0 # stack version (release-please extra-files)
lib_version: 2.3.22 # as read on 2026-12-06; the implementer pins the current one
categories: [media, productivity]
run_as_context:
  - {
      uid: 568,
      gid: 568,
      user_name: "Host user is [apps]",
      description: "Stube containers run as any non-root user and group.",
    }
  - {
      uid: 999,
      gid: 999,
      description: "Container [db] runs as the PostgreSQL user.",
    }
host_mounts: []
annotations: { min_scale_version: 25.04.0 } # lowest release the maintainer has tested
```

`ix_values.yaml` keys (names end in `image`, as the catalog requires): `image` (stube), `ml_image`, `postgres_image` (pgvector), plus the library's `container_utils_image` and `postgres_upgrade_image` as other apps declare them. The template, in the shape of the Immich template:

```jinja
{% set tpl = ix_lib.base.render.Render(values) %}
{% set backend = tpl.networks.create_internal("backend") %}
{% set perms = tpl.deps.perms("perms") %}
{% set db = tpl.deps.postgres("db", "postgres_image", pg_config, perms) %}
{% set upgrade = tpl.add_container("upgrade", "image") %}   {# command ["upgrade"], restart on-failure:1, no health check #}
{% set stube = tpl.add_container("stube", "image") %}
{% do stube.set_user(values.run_as.user, values.run_as.group) %}
{% do stube.healthcheck.set_custom_test(["CMD", "stube", "healthcheck"]) %}
{% do stube.depends.add_dependency("upgrade", "service_completed_successfully") %}
{% do stube.add_storage("/data", values.storage.data) %}
{% do stube.add_storage("/keys", values.storage.keys) %}
{% for m in values.storage.external_mounts %}
{%   do stube.add_storage("/external/" ~ m.id, {"type": "host_path", "read_only": true, "host_path_config": {"path": m.host_path}}) %}
{% endfor %}
{% do tpl.portals.add(values.network.web_port, {"scheme": "https", "host": public_host, "port": public_port}) %}
{{ tpl.render() | tojson }}
```

This is a sketch of intent, assembled from the helper names visible in the library; the implementer validates each call against the pinned library version, starting (task 14.2) with the read-only host-path mount.

Question to environment mapping:

| question                                | container setting                                                                                                |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `public_url`                            | `STUBE_SERVER__PUBLIC_URL` on `stube`; portal                                                                    |
| `setup_token`                           | `STUBE_IDENTITY__SETUP_TOKEN` (only if non-empty)                                                                |
| `network.trusted_proxies`               | `STUBE_SERVER__TRUSTED_PROXIES` as a JSON array                                                                  |
| `smtp.*`                                | mail provider keys (Cross-change need); password as a secret file                                                |
| `external_mounts[]`                     | read-only bind at `/external/<id>` + `STUBE_MODULES__FILES__EXTERNAL_MOUNTS__<ID>__…` incl. optional `…__HOUSEHOLDS` (files; D16) |
| `photo_intelligence.mode`               | `off` / `default` / `quality`: services, `ml-models` command and model keys (D16)                                |
| `geo_data.enabled`                      | adds or omits the `geo-data` one-shot (D16)                                                                       |
| `notifications.web_push.*`              | `STUBE_NOTIFY__WEB_PUSH__ENABLED`, `__CONTACT` (D16)                                                              |
| `extra_ca_file`, `config_file`          | read-only file mounts under `/etc/stube/`, `STUBE_HTTP_OUTBOUND__EXTRA_CA_FILE`, `STUBE_CONFIG` (D16)             |
| `storage.{data,db,keys,backups,models}` | volumes at `/data`, `/var/lib/postgresql/data` (library), `/keys`, `/backups`, `/models`                         |
| `resources.{stube,ml}`                  | `deploy.resources.limits`                                                                                        |
| `additional_envs`                       | `environment.add_user_envs`                                                                                      |

Database passwords: the library's Postgres helper needs the superuser password at render time and PostgreSQL applies `POSTGRES_PASSWORD` only when it first initialises the data directory. The app therefore asks for exactly one database secret, `db_admin_password` (private, required, minimum 20 characters, help text "any long random string; you never type it again; changing this answer later does not change the database"). The application role and the backup role passwords are generated by `stube upgrade` (D4) and never asked. Task 13.2 checks whether the pinned library or the install UI can generate a value; if so the question becomes optional and defaults to a generated one.

Permissions: the library's `perms` helper chowns `data`, `keys`, `backups`, `models` (check mode; `always` is not used) to `run_as`. External mounts get no action. The template refuses overlapping external paths and paths that contain or lie inside an app storage path before rendering (a Jinja check that raises a render error naming the paths).

Upgrade behaviour: documented in the truenas-app spec. The ix_volume snapshot TrueNAS takes before recreating containers is complementary to the logical pre-upgrade set, which exists because host paths are not snapshotted by default and because a snapshot cannot be restored onto another PostgreSQL major.

Distribution channel: two paths, per the spec: community-train submission (manual, may be rejected) and Install via YAML. The release attaches the app directory and `compose.yaml`; nothing writes to `truenas/apps`.

Parity: `scripts/check-deploy-parity.py` normalizes both documents (service set, image, command, environment keys, mounts by container path and mode, healthcheck test, `depends_on` conditions, networks by internal flag, `read_only`, `cap_drop`, `security_opt`) and diffs them; `parity-exceptions.yaml` lists TrueNAS-only services (`perms`, the library's `db_upgrade`).

### D11. Release pipeline

`release-please.yml` keeps its two steps and gains jobs after them; the reusable `images.yml` (`workflow_call`) contains build, merge and smoke so PR CI reuses it without the publish half.

```
release-please ─ outputs: release_created, tag_name
      │ (if release_created)
      ▼
 build (matrix: image{stube,stube-ml} × arch{amd64: ubuntu-24.04, arm64: ubuntu-24.04-arm})
      │ push by digest, no tag          # docker/build-push-action, provenance:false, sbom:false
      ▼
 merge  (per image: buildx imagetools create → index digest, untagged)
      ▼
 smoke-full (pull by digest, run `make smoke` full tier)
      ▼
 scan   (Trivy on each index + the database image; severity HIGH,CRITICAL, ignore-unfixed, exit-code 1; accepted.yaml)
      ▼
 attest (cosign sign index digests keyless; SPDX SBOM via syft; GitHub artifact attestations: provenance + SBOM; self-verify)
      ▼
 tag    (imagetools: <version>, <major>.<minor>, [<major>], [latest])
      ▼
 assets (compose bundle, TrueNAS app bundle, release notes "Images" section, gh release upload)
```

Decisions and sources:

- **Same workflow, not `on: release`.** release-please creating a release with the default `GITHUB_TOKEN` does not start other workflows (its README says so); the existing workflow already prefers `RELEASE_PLEASE_TOKEN`, but relying on a PAT for the publish trigger makes releases depend on a secret. Same-run `needs` works with either token.
- **Native arm64 runner.** `ubuntu-24.04-arm` is free for public repositories (GitHub changelog, public preview 2025-01-16; this design assumes the repository is public and the preview still applies; otherwise the same matrix uses a paid runner or QEMU with longer builds). No cross-compilation toolchain, no emulation.
- **BuildKit attestations off, GitHub attestations on.** BuildKit's `sbom`/`provenance` store attestation manifests inside the image index, which show up as `unknown/unknown` platforms in registries and confuse some pull tools; GitHub's artifact attestations (`actions/attest`) are stored as referrers and verify with `gh attestation verify`. The implementer uses whichever of `actions/attest-build-provenance` and `actions/attest` exists at implementation time; the research could not confirm whether the former is still maintained. SLSA level is not claimed (GitHub's page makes no level claim).
- **Cosign keyless by digest.** The signing identity is this repository's `release-please.yml` run on `main` or on a release tag. The last job runs the documented `cosign verify` and `gh attestation verify` commands against its own output; if the documented identity regexp is wrong, the job fails instead of the docs being wrong silently. Cosign 3.x defaults to the bundle format and deprecates OCI referrer flags (release notes of v3.1.x); the installer is pinned and the verification step guards against format drift.
- **Tag last.** Tags are applied with `imagetools create` from the signed digest, in the final step, so a tag never points at an unsigned or unscanned image. Re-running for a tag that exists with a signed digest is a no-op.
- **Scan gate.** Trivy with `severity: HIGH,CRITICAL`, `ignore-unfixed: true`, `exit-code: 1`; findings with a reason and an unexpired date in `deploy/security/accepted.yaml` are passed through `--ignorefile`/VEX. The Rust binary is built with `cargo auditable` so scanners read its dependency tree.
- **Digest-pinned downstream files.** The release assets contain `compose.yaml` and `ix_values.yaml` with `tag@digest` filled in; `latest` exists for convenience only and no file in the repository uses it.

Versioning: the workspace version in `Cargo.toml` (release-please `simple` type with the existing `extra-files` toml entry) is the stack version. `release-please-config.json` gains `extra-files` of type `generic` for `deploy/compose/.env.example` and `deploy/truenas/ix-dev/community/stube/app.yaml` (`app_version`), using `x-release-please-version` markers; `ix_values.yaml` tags are rewritten by `scripts/render-release-values.py` in the publish job (digests are unknown until then), and the catalog `version` is bumped by `scripts/bump-catalog-version.py` in the existing "sync" step of the release-please workflow, which already commits `Cargo.lock` into the release PR. `make deploy-check` fails when these disagree.

Dependabot gains `docker` entries for `server/`, `ml/` (location per photo-intelligence) and `deploy/compose/` so base and database digests move through reviewed PRs.

### D12. Smoke test

`scripts/smoke/stack.sh` (bash, `set -euo pipefail`) with Python helpers in `scripts/smoke/` for HTTP and the OIDC password sign-in (standard library only, `python3 -I`). Structure: `setup_env` → `up` → scenarios as functions → `trap cleanup EXIT INT TERM`. The environment file, the secret and any bind mount live in `mktemp -d` outside the working tree; the Compose project name and every resource carry the label `dev.stube.smoke=<run id>` (`docker compose --project-name`, a `compose.smoke.yaml` override adds the labels), and cleanup runs `docker compose down -v --remove-orphans` for that project and removes the directory. Free port: bind a socket to port 0 on `127.0.0.1`, as the existing `verify` skill does. `STUBE_SERVER__PUBLIC_URL=http://127.0.0.1:<port>` is legal because the host is loopback.

Tiers: `quick` omits `ml` and `ml-models` through Compose profiles, `full` includes them, with the model cache bind-mounted from `SMOKE_MODELS_DIR` (CI caches it with `actions/cache`) so PRs do not download gigabytes. The fixture photo and expected search hit are photo-intelligence's (Cross-change need). Upgrade scenario: `deploy/upgrade-from.txt` lists the oldest supported release; the previous release is read from `git tag`/GHCR at run time. Compose lets `docker compose -f … up` with `STUBE_IMAGE` pointing to the old tag, then the new, on the same project and volumes.

CI: `ci.yml` gains a `smoke` job (quick tier; path filter `server/**`, `deploy/**`, `.github/workflows/**`) in the `needs` of the required `ci` job, and a scheduled workflow runs the full tier and the oldest-supported upgrade nightly. The `verify` skill's stack mode calls `make smoke` with `SMOKE_TIER=quick`.

### D13. TLS and the public URL

The core demands `https` for any non-loopback `public_url`; passkeys and OIDC need a real host name. TrueNAS gives the app no HTTPS front end (no reverse proxy in the library, and no certificate preset found in the apps read), so the app's contract is: "put an HTTPS reverse proxy or tunnel you operate in front of the published port, then enter that URL". The app notes and `docs/operations/truenas.md` describe it with the community Nginx Proxy Manager app as one example. The Compose overlay ships Caddy because a plain Docker host has no other option. The loopback exception is for the smoke test and development, not for installs. This is a real friction for LAN-only installs and is recorded as a risk and an open question.

### D14. Key backup experience

The one thing the database cannot give back is the key. Three nudges, none blocking: a server log warning at every start until acknowledged; the Admin app banner driven by `key.backup.acknowledged`; the first-run checklist. Acknowledgement is bound to the fingerprint of the highest key version so a rotation re-arms it. `stube key print` is the copy path: it runs in a shell inside the container (`docker compose exec stube stube key print`, or the equivalent `docker exec` from the TrueNAS web Shell). The server never serves the key over HTTP: an administrator session that can download the key defeats sealing for anyone who steals the session.

### D15. Spec rules: schema, events, portability, standards

- Schema: `core.instance_state` (D5). No other table.
- CloudEvents: none emitted or consumed.
- Data portability: backups are PostgreSQL custom-format dumps (standard, readable by any `pg_restore` of the same or a later major) plus the blob tree in its existing documented layout; the key file is text. Backups are not exports: household export archives (core-foundation D17) remain the user-facing portability path; a backup restores an instance, an export lets a person leave. Configuration is `.env` and TOML. Nothing new is stored in a proprietary format.
- SDK and contract: no change to `stube-sdk`, the module contract, the web contract or the Dart packages. No WIT mapping change: nothing here touches `Module` or `ModuleCtx`.
- OpenAPI: two endpoints added; the Dart client is regenerated (group 12).

## Cross-change needs

From other MVP changes (what, from which; the writers of those changes are working in parallel, so these are asks, not assumptions about their text):

| from                         | need                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `client-architecture`        | A single build entry (`make web`, group 1) that produces the shell and module bundles where the crates embed them, runnable in a Node-only Docker stage. The Admin system app shows a "back up your master key" banner and a status panel from `GET /api/v1/admin/system` and sends the acknowledgement; it also shows `rollback_window_ends_at`.                                                                                                                                                           |
| `photo-intelligence`         | Owns the `stube-ml` image (its group "Container image"): Dockerfile and build context, commands `serve`, `fetch-models [--models <profile>]` and `healthcheck`, container-internal port 8091, endpoints `/healthz`, `/readyz`, `/v1/info` and `/v1/models`, bearer token from a token file, a lock file (URL + SHA-256 per model), models read from `/models`, a tiny fixture photo and expected search hit for the smoke test, and a version equal to the stack version. Distribution owns the token, the URL, the profile mapping (D16). |
| `notifications-and-outbound` | Mail provider configuration expressible as `STUBE_*` variables, with the password as a secret key (`_FILE`): host, port, security (`starttls`, `tls`, `none`), username, password, from address. Distribution maps TrueNAS question `smtp.*` and `.env` entries to them (placeholders `STUBE_MAIL__HOST`, `__PORT`, `__SECURITY`, `__USERNAME`, `__PASSWORD`, `__FROM` until confirmed).                                                                                                                 |
| `files`                      | External mounts configurable entirely through environment variables (ids matching `^[a-z0-9][a-z0-9-]{0,23}$`, an optional `households` list per mount, deny by default until an instance admin allows households through `PUT /api/v1/admin/files/mounts/{id}/households`), and a documented minimal sequence (resumable upload, download) for the smoke test. `blobs.path` stays the only place Files data lands. |
| `photos`                     | Runtime packages it needs in the server image (image decoding libraries, `ffmpeg`/`ffprobe`, `exiftool` if used) as lines in `deploy/image/runtime-packages.txt`; its GeoNames and Natural Earth entries (URL, SHA-256, licence) in `deploy/image/datasets.lock`; the setting names `ml_url`, `ml_token_FILE`, `clip_model`, `face_model` and `[geocoding] dataset` used in D16. |
| `music`                      | The `ffmpeg` line in `runtime-packages.txt`; `scratch` under `server.data_dir` (`/data/scratch`).                                                                                                                                                                                                                                                                                                                                                                                                        |
| `mobile-apps`                | None. Apps connect through `public_url`; nothing in the stack is mobile-specific.                                                                                                                                                                                                                                                                                                                                                                                                                        |

From core changes (also see "Amends"):

| from              | need                                                                                                                                                                                                                                                                                                                                       |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `core-foundation` | `stube-db` exposes a read-only `plan()`; the binary parses subcommands with `serve` as the default; `TestDb` pulls its image tag from `deploy/image/versions.toml`. Nothing else: `stube-ops` registers its config sections and routes through the existing mechanisms. |
| `identity`        | `[identity] setup_token` (Amends); the `/setup` form field names and a first-party client that allows the authorization-code flow with PKCE and the password credential from a script, for the smoke test; the admin guard (`instance:admin` flag, step-up) reused by the two routes.                                                      |
| `api-gateway`     | Route registration for a core crate with `RouteMeta.idempotency = Replay`; `instance:admin` routes without a household.                                                                                                                                                                                                                    |
| `blob-storage`    | Stable layout and README under `blobs.path/v1`; read access for `stube_backup` to `core.blobs(household_id, hash, size, state)`; `gc_grace` readable from configuration.                                                                                                                                                                   |

## Amends

- **core-foundation D6/D11 (startup sequence).** Unchanged: the server still migrates at start. The copy is made by the one-shot `stube upgrade` before it (D6 above); no guard is added. Requires `stube-db` to expose a read-only list of applied migrations only if the backup login cannot read it (it can).
- **identity, first-run bootstrap.** Adds the optional `[identity] setup_token` (first-run-setup spec). The default behaviour (generated token, logged URL, `setup-token` file) is unchanged.

No change edits another change's folder; these are statements for the owners to fold in.

### D16. Photo intelligence wiring, geo data and the extra operator options

**ML wiring.** One setting, `STUBE_ML_PROFILE` (`off`, `default`, `quality`; default `default`), drives everything; the TrueNAS question "Photo intelligence" has the same three values.

| profile   | services started            | `ml-models` command                              | `stube` settings                                                                                                            |
| --------- | --------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| `off`     | neither `ml` nor `ml-models` | none                                             | `clip_model = "none"`, `face_model = "none"`, `ml_url` unset                                                                |
| `default` | both                        | `fetch-models` with `STUBE_ML_MODELS=default`    | `clip_model = clip-xlmr-b32@1`, `face_model = faces-yunet-sface@1`                                                          |
| `quality` | both                        | `fetch-models` with `STUBE_ML_MODELS=quality`    | `clip_model = siglip2-b16@1`, `face_model = faces-yunet-auraface@1`                                                         |

Model ids come from photo-intelligence's catalog; `deploy/image/ml-profiles.toml` holds the table and `make deploy-check` fails when a listed id is not in the catalog snapshot the ML image build exports. In every profile other than `off`, `stube` gets `STUBE_MODULES__PHOTOS__ML_URL=http://ml:8091` and `STUBE_MODULES__PHOTOS__ML_TOKEN_FILE=/keys/ml/token`; `ml` gets `STUBE_ML_LISTEN=0.0.0.0:8091`, `STUBE_ML_TOKEN_FILE=/run/ml/token`, `STUBE_ML_MODEL_DIR=/models` and `STUBE_ML_MODELS=<profile>`. Compose turns `off` into no profile (`COMPOSE_PROFILES`), and that is what `.env.example` and every existing installation have: the worker needs memory and a download, so an operator adds the profile `ml` and the two `ML_URL` and `ML_TOKEN_FILE` settings to `.env` (photo-intelligence D0, group 24, which also sets its limits). `ml_url` is unset then, and the server runs without a worker; the TrueNAS template simply does not add the two services. Changing the profile later changes the model keys; photo-intelligence's reconcile job reprocesses in the background, and the new `ml-models` run fetches the missing files.

**Geo data.** Photos needs a GeoNames extract and the Natural Earth basemap (photos need N7). The `geo-data` one-shot is the only download step; Photos adopts the layout below and drops any download of its own. It runs `stube data fetch`, which reads `deploy/image/datasets.lock` (per entry: `name`, `url` with an immutable revision, `sha256`, `licence`, `dest` below `/data/photos/`; photos writes the entries), downloads with `.partial` files, verifies the hash, renames and records the result in the marker `/data/photos/geo-data.json`.

Folder layout and file names (fixed by this change; names are those of the upstream files):

| dataset       | folder                    | files                                                                                                    | licence   |
| ------------- | ------------------------- | -------------------------------------------------------------------------------------------------------- | --------- |
| GeoNames      | `/data/photos/geonames/`  | `cities1000.txt`, `admin1CodesASCII.txt`, `countryInfo.txt`                                              | CC BY 4.0 |
| Natural Earth | `/data/photos/basemap/`   | `ne_50m_land.geojson`, `ne_50m_admin_0_boundary_lines_land.geojson`, `ne_50m_populated_places_simple.geojson` | public domain |

Photos maps `/data/photos/geonames/` to `[modules.photos.geocoding] dataset` (its default `<data_dir>/photos/geonames/` already matches) and serves `GET /map/basemap` from `/data/photos/basemap/`. The one-shot is idempotent, makes no request when the marker matches, and its failure never blocks `stube`: photos runs without geocoding and basemap until the files appear (`GET /api/photos/v1/status` says so). It sits on the egress network only, holds no credential and sees only the `photos` subpath of `data`. `STUBE_GEO_DATA=off` skips it. The backup excludes `data/photos` like `models`: it is re-fetched.

**Extra operator options.** TrueNAS questions and `.env` entries exist for `[notify.web_push] enabled` and `contact` (`STUBE_NOTIFY__WEB_PUSH__ENABLED`, `STUBE_NOTIFY__WEB_PUSH__CONTACT`), `[http_outbound] extra_ca_file` (an optional host file mounted read-only at `/etc/stube/extra-ca.pem` with `STUBE_HTTP_OUTBOUND__EXTRA_CA_FILE` pointing at it) and an optional `stube.toml` (a host file mounted read-only at `/etc/stube/stube.toml` with `STUBE_CONFIG`). The last is the supported way to set options that are TOML-only, such as `private_allow` under `[http_outbound]`; the README names it for that purpose and warns that it widens the server-side request guard.

**External mount households.** Each external mount takes an optional `households` list (household identifiers as files accepts them). Rendered as a JSON array in `STUBE_MODULES__FILES__EXTERNAL_MOUNTS__<ID>__HOUSEHOLDS`; absent or empty means deny by default until an instance admin allows households through files' admin endpoint (`PUT /api/v1/admin/files/mounts/{id}/households`, union with configuration). Mount ids match `^[a-z0-9][a-z0-9-]{0,23}$`, the same expression as in files, so `STUBE_…` variable names use the id upper-cased with `-` replaced by `_`; because `__` separates config path segments, the template (and `init.sh --check`) also refuses ids containing `--`.

## Risks / Trade-offs

- [The community train may reject or delay the app] → Install via YAML works from the same `compose.yaml` and is smoke-tested; the app directory is kept submission-ready and renders in CI with the catalog's own scripts.
- [LAN-only installs cannot use Stube without an HTTPS front end, because `public_url` must be `https`] → Documented prominently; Caddy overlay for Docker hosts; an in-app TLS option is an open question. The smoke test uses the loopback exception.
- [`pg_dump` of a large instance (embeddings, metadata) is slow and large] → Scheduled backups run in a sidecar, the pre-upgrade backup is database only, `--with-blobs` is off by default, and the free-space check fails early. ZFS snapshots are the recommended primary path.
- [A pre-upgrade backup that cannot restore is worse than none] → `verify --deep` restores into a scratch database; the smoke test restores for real and rolls back from a pre-upgrade set; the pre-upgrade step runs the shallow verify before migrating.
- [The key and the data live on the same pool] → The acknowledgement flow pushes the key to a password manager; `key verify` checks the copy; the docs say a key kept only on the pool dies with the pool.
- [Blob GC can remove objects a rolled-back database still references] → The rollback window is stated, reported in the status endpoint, and `restore` verifies blob presence and exits 3 with the list.
- [The superuser password sits in a Compose secret file or a TrueNAS answer] → Only `db`, `upgrade` and `restore` see it; the server refuses to start with it; the database is on an internal network.
- [Keyless signing identities are bound to workflow names] → The publish job self-verifies with the documented command; renaming the workflow is a release-pipeline change that updates the docs in the same PR.
- [Depending on the catalog library's behaviour] → `lib_version` is pinned, CI renders against a pinned `truenas/apps` commit, and the parity check catches drift between the template and Compose.
- [Native arm64 runners may not stay free] → The matrix is data; swapping the runner label or using QEMU needs no design change.
- [The image carries `ffmpeg` and image libraries for modules] → Packages are declared with owner and reason, scanned, and removed when their module is.
- [`MIN_UPGRADE_FROM` forces step upgrades] → Intended: it is the guard for expand/contract. The release notes state it; the admin status shows the deployed version.

## Migration Plan

- **Forward.** First release containing this change: new images and files; the migration `core/ops/0001` creates `core.instance_state`. A deployment that ran an earlier build without `stube upgrade` has no `deployed` record and no provisioning; `stube upgrade` provisions (roles, extension), treats the database as unrecorded and proceeds if the applied set is a prefix of the binary's.
- **Rollback of this change.** Restore the pre-upgrade backup and start the previous image; the Compose `upgrade` service and the `backup` sidecar are removed from the previous definition. No down migration.
- **TrueNAS.** App rollback returns the ix_volumes to TrueNAS's snapshot; with host-path storage use `stube restore` (truenas-app spec).

## Problem types

| type                                 | status | where                                       |
| ------------------------------------ | ------ | ------------------------------------------- |
| `urn:stube:problem:validation`       | 400    | malformed fingerprint (`/fingerprint`)      |
| `urn:stube:problem:unauthenticated`  | 401    | no or invalid token                         |
| `urn:stube:problem:step-up-required` | 401    | stale authentication on the acknowledgement |
| `urn:stube:problem:forbidden`        | 403    | any principal without `instance:admin`      |
| `urn:stube:problem:conflict`         | 409    | acknowledgement of a stale fingerprint      |
| `urn:stube:problem:not-ready`        | 503    | during startup (gateway)                    |
| `urn:stube:problem:internal`         | 500    | unexpected failure                          |

No new slug: the CLI has exit codes, not problem documents.

## Alternatives not adopted

- **Initdb scripts to create roles.** They run only on an empty data directory, so a new role or grant in a later release would never apply; `stube upgrade` is idempotent and runs on every start.
- **Backup inside the server process.** It would need `stube_backup` credentials in the process that serves requests, and a bug there could exfiltrate every household at once.
- **A backup REST endpoint.** A browser session would be able to trigger or download a full dump.
- **Our own Postgres image.** See D2.
- **A `worker` container in the MVP stack.** Adds an extra process and queue configuration for no demonstrated need; `stube worker` exists for later.
- **Publishing from `on: release`.** Needs a PAT for the trigger, see D11.
- **A database row as the pre-upgrade marker.** Chicken-and-egg with the migration that creates the table.

## Open Questions

1. TLS for the TrueNAS app: a certificate-backed proxy sidecar (the library's certificate support was not verified) would remove the main LAN friction.
2. Whether to default to PostgreSQL 18 once photo and music workloads exist to measure it.
3. Whether Stube should encrypt backup sets itself (age) so operators need not.
4. GHCR retention for untagged per-architecture digests after merges.
5. Whether `ml` should share the `models` volume with other apps' models on a TrueNAS host (a future "AI" bundle).
6. The default web port: chosen by running the catalog's `port_validation.py` against the pinned `truenas/apps` commit at implementation.

## Sources (read 2026-12-06)

TrueNAS and its catalog: `github.com/truenas/apps` README and `CONTRIBUTIONS.md`; `ix-dev/community/immich/{app.yaml,ix_values.yaml,questions.yaml,templates/docker-compose.yaml}`; `library/2.3.22/{container,storage,deps_postgres,deps_perms,healthcheck,portals,render,resources}.py`; `github.com/truenas/middleware` `src/middlewared/middlewared/plugins/apps/{upgrade,rollback,custom_app_utils,compose_utils}.py` and `plugins/catalog/utils.py`; TrueNAS docs 25.10 "Apps" and "Install Custom App Screens"; 25.10 version notes (25.10.8 current on 2026-11-05); `apps.truenas.com/managing-apps/installing-custom-apps`. Statements marked "could not verify" in the research (26.x app changes, a certificate preset, a built-in reverse proxy, an official backup procedure, container health in the UI) are not relied on.

Containers and release: Compose Specification (`healthcheck`, `depends_on` conditions, `read_only`, `cap_drop`, `security_opt`, volumes long syntax with `create_host_path`); Docker docs "Multi-platform image with GitHub Actions" and "Build attestations"; GitHub docs "Use artifact attestations" and "Working with the Container registry"; `sigstore/cosign` releases (3.1.x bundle default); `googleapis/release-please-action` README (outputs; `GITHUB_TOKEN` events do not trigger workflows); `aquasecurity/trivy-action`; `rust-secure-code/cargo-auditable`; `docker/metadata-action`.

Database: `pgvector/pgvector` README and `vector.control` (no `trusted`; `CREATE EXTENSION` per database, `ALTER EXTENSION UPDATE`); Docker Hub tags `pgvector/pgvector` (`pg17`, `pg18`, trixie variants, amd64 and arm64); docker-library `postgres` README (init scripts only on an empty data directory; version-specific `PGDATA` from 18); PostgreSQL documentation "File System Level Backup" (snapshot looks like a crash; data and WAL in one snapshot) and `pg_dump` (`--snapshot`, `--exclude-extension`).

### Compose recovery staging for #1593 and #1594

Until group 3 replaces provision.sh, provision the D4 reader there. A separate
volume mounted at /backups on upgrade and /keys on backup uses directories
already owned by the image user. Sharing the server keys volume would give
the scheduler the master key and a writable database login, and the server
the BYPASSRLS credential. This volume contains only regenerable credentials.

The Compose recovery slice uses the D3 command names and environment
settings before the general configuration and upgrade commands land.
On PostgreSQL 16 as well as newer clients select core and m_* schemas
explicitly instead of --exclude-extension (vector lives in public). Provision btree_gin on the replacement too, since Search and Music index household UUIDs with GIN.
Use the exporting transaction itself for the object list. Record each
household UUID, hash and size alongside row counts in the manifest for
offline verification. The portable workflow requires --with-blobs and
a separately saved key. Database-only exports and opt-in key inclusion
remain separate group 4 work. Only local filesystem blobs are supported.

For clean replacement run pg_restore directly as the provisioned stube login
with no administrator credentials in the child. This is the same owner as
D7's SET ROLE but cannot reset to a privileged session. Deep verification
uses the administrator only to create, provision and remove a uniquely
named scratch database and disposable login. Only that login executes the
archive. After checking forced RLS, compare inventory as the restored owner
inside a rolled-back transaction. Keep the application credential out of
the verification subprocess. Do not execute
archive statements as an administrator. Only restore trusted sets. Checksums
detect damage, not malicious replacements of both dump and manifest.

For the first clean replacement, provision a blank Compose database with
the upgrade one-shot before running restore. Refuse all replacement flags.
Stage verified blobs on the destination filesystem, restore the dump in a
single transaction and check its inventory against the manifest before
publishing the blob tree and installing the separately saved key. If a
post-commit check fails, keep the replacement offline and retry on new
empty storage. Never delete or overwrite an existing instance.

The backup profile is opt-in. The separate-storage overlay replaces only
the scheduler's /backups mount with a pre-existing operator path. Check
its .stube-backup marker every minute, including between due times.
A one-shot schedule --once runs the same due check and returns; restarting
the service resets failure backoff. Each daily set contains its own object
paths. Reuse an immutable object from the previous complete set by hard
link when supported, after checking the hash. Fall back to copying on
filesystems without hard links. The manifest is the final publication step.

Run the same synthetic household assertions in the image workflow and on
local throwaway clusters. On a hosted Linux runner isolate the Compose
project and database volume with random names and keep the destination
on /dev/shm (tmpfs). Tear down the source before provisioning replacement
volumes. The image job never contacts a home server.
