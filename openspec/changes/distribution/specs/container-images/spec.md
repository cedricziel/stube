# Spec Delta: container-images

## Purpose

Defines the container images Stube ships: what they contain, who they run as, how they are labelled, and which commands they expose, so that every deployment target runs the same bytes.

## ADDED Requirements

### Requirement: Two images are built from this repository

The repository SHALL build a server image `ghcr.io/cedricziel/stube` and an ML worker image `ghcr.io/cedricziel/stube-ml`. The database SHALL be the upstream `pgvector/pgvector` image, referenced by tag and digest in one file (`deploy/image/versions.toml`) that every deployment artifact reads. No other image is part of the stack, except the optional TLS overlay's proxy image (see compose-deployment).

#### Scenario: Image set matches the stack

- **WHEN** `make deploy-check` collects every `image:` reference from `deploy/compose/compose.yaml` and the rendered TrueNAS app
- **THEN** the set equals {`ghcr.io/cedricziel/stube`, `ghcr.io/cedricziel/stube-ml`, the pgvector image from `versions.toml`}, and each reference carries a version tag and a `sha256` digest

#### Scenario: Unpinned image

- **WHEN** a Compose service references an image without a digest in a release build
- **THEN** `make deploy-check` fails naming the service and the image

### Requirement: The server image is one binary with its web assets embedded

The server image SHALL contain the `stube` binary built with the web shell and every enabled module's web bundle embedded, and SHALL NOT contain Node.js, a Rust toolchain, source code (except the license material in `/licenses`) or build caches. The Svelte/Vite build runs in a build stage using the single build entry point that client-architecture provides.

#### Scenario: Shell served from the image

- **WHEN** a container from the server image starts with a valid configuration and a client requests `GET /`
- **THEN** the response is the web shell document, with no volume mounted for web assets

#### Scenario: Image content audit

- **WHEN** the image file system is listed in CI
- **THEN** it contains no `node`, `npm`, `cargo`, `rustc` or `.git` path, and no `.rs` or `.svelte` file

### Requirement: Runtime dependencies are declared, not discovered

The server image SHALL install exactly the Debian packages listed in `deploy/image/runtime-packages.txt`, one per line with the owning change and the reason as a trailing comment, plus the PostgreSQL client tools whose major version equals the pinned database's major version. A module that shells out to an external program SHALL add a line to that file; the image build SHALL fail when a package is installed that is not listed.

#### Scenario: Client tools match the database

- **WHEN** the pinned database image is PostgreSQL 17
- **THEN** `pg_dump --version` and `pg_restore --version` in the server image report major version 17

#### Scenario: Undeclared package

- **WHEN** the `Dockerfile` installs `ffmpeg` and `runtime-packages.txt` does not list it
- **THEN** the image build fails naming `ffmpeg`

### Requirement: Containers run as an unprivileged user and tolerate a read-only root

The server and ML images SHALL set a non-root default user (`10001:10001`), SHALL NOT require any capability, and SHALL write only below declared volume paths (`/data`, `/keys`, `/backups`, `/models`) and `/tmp`. Both SHALL start with a read-only root file system and `no-new-privileges`. The image SHALL NOT change ownership of a mounted volume at start; running as another user is the deployment's decision.

#### Scenario: Start with a read-only root

- **WHEN** the server image starts with `read_only: true`, tmpfs on `/tmp`, writable volumes and `cap_drop: [ALL]`
- **THEN** the process reaches readiness

#### Scenario: Write outside a volume

- **WHEN** a process in the container tries to create `/usr/local/bin/x` in a read-only start
- **THEN** the write fails and the server's readiness is unaffected

#### Scenario: Arbitrary non-root user

- **WHEN** the container starts with `user: 568:568` on volumes owned by 568
- **THEN** it starts and writes its key file with mode `0600` owned by 568

### Requirement: Images are multi-architecture

Every published image tag SHALL be an OCI image index with manifests for `linux/amd64` and `linux/arm64`. The two manifests SHALL be built from the same commit, lock files and base-image digests.

#### Scenario: Index content

- **WHEN** `docker buildx imagetools inspect ghcr.io/cedricziel/stube:<version>` runs against a release
- **THEN** it lists exactly `linux/amd64` and `linux/arm64` runnable manifests

#### Scenario: Lock file drift

- **WHEN** `cargo build --locked` or `npm ci` would change a lock file during the image build
- **THEN** the build fails

### Requirement: Images carry source and license information

Each Stube image SHALL set the OCI annotations `org.opencontainers.image.source`, `.version`, `.revision`, `.licenses` (`AGPL-3.0-only`), `.title` and `.description`, and SHALL contain `/licenses/LICENSE`, `/licenses/SOURCE.txt` (repository URL and commit) and `/licenses/THIRD-PARTY.txt` (generated from the Cargo and npm trees, and the Python distribution for `stube-ml`).

#### Scenario: Labels

- **WHEN** `docker inspect` reads a published server image
- **THEN** `org.opencontainers.image.source` is `https://github.com/cedricziel/stube`, `.revision` equals the release commit, and `.version` equals the image tag

### Requirement: The server offers source to network users

The AGPL-3.0 §13 obligation to offer the source to network users SHALL be met by `GET /.well-known/stube` carrying `links.source`, set from the build-time `STUBE_SOURCE_URL` that the image build passes.

#### Scenario: Source link at runtime

- **WHEN** a client calls `GET /.well-known/stube` on a server started from the image
- **THEN** `links.source` equals the `STUBE_SOURCE_URL` baked in at build time

### Requirement: The binary exposes the operational subcommands

The `stube` binary SHALL accept the subcommands `serve`, `worker`, `healthcheck`, `upgrade`, `backup`, `restore`, `key` and `admin` (the last two owned by identity and this change). With no subcommand it SHALL behave as `serve`, so existing invocations keep working. The image `ENTRYPOINT` SHALL be `["stube"]` and its default `CMD` SHALL be `["serve"]`.

#### Scenario: No subcommand

- **WHEN** `stube` starts with no arguments and a valid configuration
- **THEN** it behaves exactly as `stube serve`

#### Scenario: Unknown subcommand

- **WHEN** `stube frobnicate` runs
- **THEN** it exits with status 2 and prints the list of subcommands

### Requirement: The healthcheck command needs no shell or extra tools

`stube healthcheck` SHALL request `/readyz` on the loopback address of the configured public listener, SHALL exit 0 only on `200`, and SHALL exit 1 on any other outcome within 3 seconds. It SHALL read the same configuration as `serve` and print nothing on success.

#### Scenario: Ready server

- **WHEN** the server is ready and `stube healthcheck` runs in the same container
- **THEN** it exits 0

#### Scenario: Server still migrating

- **WHEN** migrations are running and `stube healthcheck` runs
- **THEN** it exits 1 because `/readyz` answers `503`

#### Scenario: Server not listening

- **WHEN** nothing listens on the configured port
- **THEN** `stube healthcheck` exits 1 within 3 seconds

### Requirement: The ML image has no network use at runtime except model fetching

The `stube-ml` image (owned by photo-intelligence) SHALL NOT contain model weights. Its `fetch-models [--models <profile|keys>]` command (default profile `default`) SHALL download the models of that profile named in the image's lock file into `/models`, verify each against its pinned SHA-256 and exit non-zero on any mismatch. Its `serve` command SHALL open no outbound connection and read models only from `/models`.

#### Scenario: Checksum mismatch

- **WHEN** a downloaded model's SHA-256 differs from the lock file
- **THEN** `fetch-models` deletes the partial file, exits non-zero naming the model, and leaves previously verified models in place

#### Scenario: Already fetched

- **WHEN** `/models` already holds every model with the expected digest
- **THEN** `fetch-models` makes no network request and exits 0

#### Scenario: Serve without egress

- **WHEN** `serve` runs on a network with no route to the internet
- **THEN** it reaches readiness and `GET /readyz` answers `200`

### Requirement: The ML worker exposes health and version endpoints

The `stube-ml` `serve` command SHALL expose `GET /healthz`, `GET /readyz` (ready once every model is loaded), `GET /v1/info` (API version and model digests) and `GET /v1/models` on the container-internal port only, and its `healthcheck` command SHALL probe `/readyz` without a shell. Every route except health and metrics SHALL require the bearer token read from `STUBE_ML_TOKEN_FILE`.

#### Scenario: Not ready until models load

- **WHEN** the worker has started but one model is still loading
- **THEN** `GET /readyz` answers 503 and `stube-ml healthcheck` exits 1

#### Scenario: Info endpoint

- **WHEN** `GET /v1/info` is requested with the token
- **THEN** the response names the API version and the SHA-256 of each loaded model

#### Scenario: Missing token

- **WHEN** `GET /v1/info` is requested without the bearer token
- **THEN** the response is 401 with a problem document

### Requirement: Image builds are reproducible in their inputs

Base images SHALL be referenced by digest in the `Dockerfile`s; the Rust toolchain SHALL come from `rust-toolchain.toml`; builds SHALL run with `--locked`/`npm ci`/hash-pinned Python requirements. A Dependabot configuration for the `docker` ecosystem SHALL keep base-image digests current.

#### Scenario: Unpinned base

- **WHEN** a `FROM` line has a tag but no digest
- **THEN** `make deploy-check` fails naming the file and line

#### Scenario: Unpinned Python requirement

- **WHEN** a requirement in the ML image lacks a `--hash`
- **THEN** the image build fails
