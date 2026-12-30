# Spec Delta: compose-deployment

## Purpose

Defines the canonical Docker Compose stack: its services, networks, volumes, start order, health checks and hardening. It runs on any Docker host, is the supported "Install via YAML" path on TrueNAS, and is the reference the TrueNAS app must match.

## ADDED Requirements

### Requirement: One canonical Compose file defines the stack

`deploy/compose/compose.yaml` SHALL define these services: `db` (pgvector), `upgrade` (one-shot), `stube` (server), `ml-models` (one-shot), `ml`, `backup` and `geo-data` (one-shot). It SHALL validate with `docker compose config` and SHALL need only the files in `deploy/compose/` and an environment file created from `.env.example` by `deploy/compose/init.sh`.

#### Scenario: Valid file

- **WHEN** `docker compose -f deploy/compose/compose.yaml --env-file deploy/compose/.env.example config` runs in CI
- **THEN** it exits 0 and lists the seven services

#### Scenario: First start on a clean host

- **WHEN** an operator runs `deploy/compose/init.sh` and then `docker compose up -d`
- **THEN** `init.sh` has created `.env` and `secrets/db_admin_password` (32 random bytes, hex; mode `0644` inside the `0700` directory `secrets/`, because Compose bind-mounts file secrets with their host owner), all services reach `healthy` or exit 0 (the one-shots), and `GET /readyz` answers `200`

#### Scenario: Init does not overwrite

- **WHEN** `init.sh` runs again and `.env` and the secret exist
- **THEN** it changes neither and exits 0

### Requirement: Start order follows readiness, not timing

Services SHALL declare `depends_on` with conditions: `upgrade` waits for `db` `service_healthy`; `stube` and `backup` wait for `upgrade` `service_completed_successfully`; `ml` waits for `upgrade`, which writes its token, and for `ml-models`, both `service_completed_successfully`. `stube` SHALL NOT depend on `ml` or `geo-data`, so a missing or slow ML worker or a failed dataset download never blocks the server.

#### Scenario: Database slow to start

- **WHEN** `db` takes 40 seconds to become healthy
- **THEN** `upgrade` and `stube` start only after it is healthy and no service restarts in a loop meanwhile

#### Scenario: Upgrade fails

- **WHEN** the `upgrade` one-shot exits non-zero
- **THEN** `stube` and `backup` never start and `docker compose ps` shows `upgrade` exited with a non-zero code

#### Scenario: ML worker unavailable

- **WHEN** `ml` is stopped
- **THEN** `stube` stays healthy and `/readyz` answers `200`

### Requirement: Every long-running service has a health check

`db` SHALL use `pg_isready` over TCP, because the first-run server of the image listens on its socket only; `stube` SHALL use `stube healthcheck`; `ml` SHALL use `stube-ml healthcheck`; `backup` SHALL use `stube backup healthcheck`. Each SHALL set `interval`, `timeout`, `retries` and a `start_period` that covers the service's slowest normal start (60 seconds for `stube`, 120 seconds for `ml`).

#### Scenario: Healthy stack

- **WHEN** the stack is up for two minutes
- **THEN** `docker compose ps` reports `db`, `stube`, `ml` and `backup` as `healthy`

#### Scenario: Server loses the database

- **WHEN** `db` is stopped
- **THEN** `stube` is reported `unhealthy` within `interval × retries` and is not restarted by Compose

#### Scenario: Stale backup scheduler

- **WHEN** the `backup` scheduler loop has not run for more than two minutes
- **THEN** `stube backup healthcheck` exits 1

### Requirement: Networks isolate the database and the ML worker

`db`, `ml`, `upgrade` and `backup` SHALL be attached only to an `internal` network (`backend`) that has no route to the outside. `stube` SHALL be attached to `backend` and to a default network that has egress (federation, SMTP and `http_outbound` need it). `ml-models` and `geo-data` SHALL be attached only to an egress network and SHALL NOT reach `db` or `stube`. Only `stube`'s public port SHALL be published.

#### Scenario: ML worker has no egress

- **WHEN** a process in the `ml` container tries to reach an address outside the Compose networks
- **THEN** the connection fails

#### Scenario: Database not published

- **WHEN** `docker compose ps --format json` is read
- **THEN** only `stube` lists a published port, and the admin listener (9464) is published by no service

#### Scenario: Model fetcher isolated

- **WHEN** `ml-models` runs
- **THEN** it can resolve and reach the model host, and cannot connect to `db:5432`

### Requirement: Services are hardened by default

Every Stube service (`upgrade`, `stube`, `ml-models`, `ml`, `backup`, `geo-data`) SHALL set `read_only: true`, a `tmpfs` for `/tmp`, `cap_drop: [ALL]`, `security_opt: [no-new-privileges:true]` and a non-root `user` (`${STUBE_UID:-10001}:${STUBE_GID:-10001}`). `db` SHALL run as the image's `postgres` user with `no-new-privileges`. `db` SHALL set `stop_signal: SIGINT` and `stop_grace_period: 60s`.

#### Scenario: Hardening audit

- **WHEN** `make deploy-check` inspects `docker compose config` output
- **THEN** every Stube service has the five settings, and it fails naming any service that lacks one

### Requirement: The server gets time to shut down

`stube` SHALL set `stop_grace_period` greater than `server.shutdown_timeout` by at least 10 seconds.

#### Scenario: Shutdown inside the grace period

- **WHEN** `docker compose stop stube` runs while a request is in flight and `server.shutdown_timeout` is 30 seconds
- **THEN** the container exits with status 0 and not 137

### Requirement: State and backup credentials live in separate named volumes

The stack SHALL declare the volumes `db` (`/var/lib/postgresql/data`), `data` (`/data`: blob tree, staging, scratch, setup token), `keys` (`/keys`: `master.key` and application login in `/keys/db`), `backups` (`/backups`), `models` (`/models`) and `backup_keys`. `server.data_dir` SHALL be `/data`, `blobs.path` `/data/blobs` and `blobs.staging_dir` `/data/staging` (one file system, as blob-storage requires for atomic publish), and `server.master_key_file` `/keys/master.key`.

#### Scenario: Volume ownership from the image

- **WHEN** Docker creates the named volumes on first start
- **THEN** `/data`, `/keys`, `/backups` and `/models` are owned by `10001:10001` because the image creates them with that owner

#### Scenario: Bind mounts

- **WHEN** an operator replaces the `data` volume by a bind mount to `/srv/stube/data` using the documented override file
- **THEN** the stack starts when that directory is writable by the configured user, and fails with the server's own "not writable" error naming `blobs.path` otherwise

#### Scenario: Backup sidecar cannot write data

- **WHEN** the `backup` container tries to create a file under `/data`
- **THEN** the write fails because the mount is read-only

#### Scenario: Server cannot alter backups

- **WHEN** the `stube` container tries to delete a file under `/backups`
- **THEN** the operation fails because the mount is read-only

### Requirement: Volumes are mounted with the least access each service needs

`ml` SHALL mount `models` read-only. `backup` SHALL mount `data` and `backup_keys` read-only. Only upgrade and backup SHALL mount `backup_keys`. The scheduler SHALL NOT mount `keys`. `stube` SHALL mount `backups` read-only so it can read backup manifests for the admin status, and SHALL be unable to write there.

#### Scenario: Model volume read-only for the worker

- **WHEN** a process in the `ml` container writes to `/models`
- **THEN** the write fails because the mount is read-only

### Requirement: Photo intelligence starts only when the operator adds it

The Compose profile `ml` SHALL be off by default; without it `ml` and `ml-models` SHALL NOT start and `stube` SHALL receive neither a worker address nor a token file. With it, `ml-models` and `ml` SHALL use the models of `STUBE_ML_PROFILE` (`default` or `quality`, default `default`), `stube` SHALL receive the worker URL `http://ml:8091` and the token file path that `.env.example` offers beside the profile, and `ml` SHALL mount only the `ml` subdirectory of `keys`, read-only.

#### Scenario: Switched off

- **WHEN** `COMPOSE_PROFILES` does not name `ml` and the stack starts
- **THEN** no `ml` or `ml-models` container exists and `stube` reaches readiness

#### Scenario: Token wired

- **WHEN** the operator adds the profile `ml` and the two settings
- **THEN** `stube` and `ml` read the same token file and `ml` cannot read `/keys/master.key`

#### Scenario: Wrong token

- **WHEN** a request reaches `ml` with a token other than the generated one
- **THEN** the worker answers 401

### Requirement: Geographic data is fetched by a one-shot

The `geo-data` service SHALL run `stube data fetch`, which downloads the datasets in `deploy/image/datasets.lock` into `/data/photos/geonames/` and `/data/photos/basemap/` (file names as in design D16), verifies each SHA-256 and writes a marker. It SHALL mount only the `photos` subpath of `data`, hold no credential and be skipped when `STUBE_GEO_DATA=off`.

#### Scenario: Hash mismatch

- **WHEN** a downloaded dataset differs from its pinned SHA-256
- **THEN** the partial file is deleted, the service exits non-zero naming the dataset, and `stube` stays healthy

#### Scenario: Already fetched

- **WHEN** the marker matches the lock file
- **THEN** the service makes no request and exits 0

### Requirement: Secrets are files, never environment values

The database administrator password SHALL reach `db`, `upgrade` and `restore` through a Compose `secrets:` file read by `POSTGRES_PASSWORD_FILE` and `STUBE_OPS__ADMIN_PASSWORD_FILE`. The server and the backup scheduler SHALL receive no administrator credential. `docker compose config` output and container environments SHALL contain no password.

#### Scenario: No secret in the environment

- **WHEN** `docker inspect` is read for every container of a running stack
- **THEN** no `Env` entry contains a password or a database URL with a password

#### Scenario: Server without admin credential

- **WHEN** `stube` starts with `STUBE_OPS__ADMIN_PASSWORD` or its `_FILE` variant set
- **THEN** it refuses to start naming `ops.admin_password` and stating that the administrator credential must not reach the server

### Requirement: Configuration is environment-first with an optional file

All Stube settings the stack needs SHALL be expressible as `STUBE_*` environment variables in `.env` (public URL, SMTP, web push, extra CA file, trusted proxies, external mounts with their household lists, log format). Advanced operators MAY mount a `stube.toml` through a documented override and set `STUBE_CONFIG`. `.env.example` SHALL contain every variable the stack reads, with a comment each, and `STUBE_SERVER__PUBLIC_URL` SHALL be required.

#### Scenario: Missing public URL

- **WHEN** `docker compose up` runs with `STUBE_SERVER__PUBLIC_URL` unset
- **THEN** Compose fails with a message naming the variable before any container starts

#### Scenario: Plain HTTP on a LAN host

- **WHEN** `STUBE_SERVER__PUBLIC_URL=http://nas.local:8080`
- **THEN** the server refuses to start naming `server.public_url` and stating that `https` is required (core-foundation), and the stack docs point to the TLS overlay and external proxies

### Requirement: The server publishes on loopback unless told otherwise

The published port SHALL bind `${STUBE_BIND:-127.0.0.1}:${STUBE_PORT:-8080}`. `server.trusted_proxies` SHALL default to empty, and the TLS overlay SHALL set it to the overlay network's CIDR.

#### Scenario: Default exposure

- **WHEN** the stack runs with defaults
- **THEN** port 8080 is reachable on the host's loopback and not on its LAN address

### Requirement: An optional TLS overlay terminates HTTPS

`deploy/compose/compose.tls.yaml` SHALL add a Caddy service (upstream image pinned by digest) that obtains certificates for `STUBE_DOMAIN` through ACME, proxies to `stube:8080`, sets `X-Forwarded-*` headers, and publishes 80 and 443. When the overlay is used, `stube` SHALL NOT publish its own port.

#### Scenario: Overlay

- **WHEN** the operator runs `docker compose -f compose.yaml -f compose.tls.yaml up -d` with `STUBE_DOMAIN` and a matching `STUBE_SERVER__PUBLIC_URL`
- **THEN** 443 reaches the server through the proxy, 8080 is not published, and `server.trusted_proxies` contains the proxy network CIDR

#### Scenario: Domain mismatch

- **WHEN** `STUBE_DOMAIN` differs from the host of `STUBE_SERVER__PUBLIC_URL`
- **THEN** `init.sh --check` fails naming both values

### Requirement: External storage is mounted read-only through an overlay

`deploy/compose/external-mounts.example.yaml` SHALL show a bind mount with `read_only: true` and `create_host_path: false` of a host directory at `/external/<id>` (id matching `^[a-z0-9][a-z0-9-]{0,23}$`) and the matching environment variables for `[modules.files.external_mounts]`, including the optional `households` list. The stack SHALL NOT mount any host path read-write except the `data`, `keys` and `backups` volumes' bind variants.

#### Scenario: Missing host path

- **WHEN** the configured external host directory does not exist
- **THEN** `docker compose up` fails and does not create it

#### Scenario: Read-only enforced

- **WHEN** a process in the `stube` container writes to `/external/<id>/x`
- **THEN** the write fails with "read-only file system"

### Requirement: Upgrading a Compose host is pull and up

An operator SHALL upgrade by changing `STUBE_VERSION` (or the pinned digests) in `.env` and running `docker compose pull && docker compose up -d`. The `upgrade` one-shot provisions the database roles and runs `stube upgrade` before the server migrates (see the upgrades capability). Downgrading by tag alone SHALL be refused by the server with the "database newer than binary" error.

#### Scenario: Upgrade

- **WHEN** an operator bumps the version and runs `pull` and `up -d`
- **THEN** `upgrade` writes a database-only pre-upgrade set to the destination and exits 0, then `stube` starts on the new image and migrates

#### Scenario: Where the copy step finds its inputs

- **WHEN** `compose.backup.yaml` is applied
- **THEN** the destination is mounted into `upgrade` at `/destination` with `STUBE_BACKUP__DIR` naming it, and without the overlay no destination is configured
- **AND** the backup login is read from `backup_keys` for that command alone, because the recovery overlay runs `restore` on the same service with the application login
- **AND** `STUBE_UPGRADE__WITHOUT_COPY` reaches the command from `.env`

#### Scenario: Upgrade without a destination

- **WHEN** no destination is configured and an operator runs `up -d` on a newer image
- **THEN** `upgrade` logs that the update runs without a copy and exits 0, and `stube` starts

#### Scenario: Destination that cannot take the copy

- **WHEN** the destination is configured but its marker is missing, it is full or unreachable
- **THEN** `upgrade` exits 2 naming the cause, `stube` never starts, the database and files are unchanged, and the server may be down because Compose replaces its container when the image changed, unless `STUBE_UPGRADE__WITHOUT_COPY=true` is set

#### Scenario: The step run on its own before `up`

- **WHEN** the destination cannot take the copy and an operator runs `docker compose run --rm --no-deps upgrade` before `up -d`
- **THEN** the step exits 2 naming the cause, the running server's container is untouched and keeps answering, and `up -d` is never run

#### Scenario: Tag downgrade

- **WHEN** an operator sets an older `STUBE_VERSION` without restoring a backup
- **THEN** `upgrade` or `stube` fails naming the unknown migration and the restore procedure, and no data changes

### Requirement: Compose files pin and check their inputs

`compose.yaml` SHALL reference images through variables with defaults that carry a tag and a digest (`${STUBE_IMAGE:-ghcr.io/cedricziel/stube:<version>@sha256:<digest>}`), SHALL NOT use `latest`, and SHALL NOT use `privileged`, `network_mode: host`, the Docker socket or `pid: host`.

#### Scenario: Forbidden option

- **WHEN** a service sets `privileged: true`
- **THEN** `make deploy-check` fails naming the service
