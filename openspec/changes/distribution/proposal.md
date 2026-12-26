# Proposal: distribution

## Why

Stube is only useful once a family can install it on a NAS, keep it running, upgrade it without losing data and restore it after a disk failure. The MVP target is a TrueNAS SCALE app. Nothing in the eight core changes or the other MVP changes says how the pieces (server binary with embedded web shell and module bundles, the `stube-ml` worker, PostgreSQL with pgvector) are built, signed, published, wired together, initialised, upgraded or backed up. Those decisions interact with hard constraints the core already fixed:

- The server refuses a database role that is a superuser, has `BYPASSRLS` or holds `TEMP`, and `CREATE EXTENSION vector` needs a superuser. Someone has to provision the role and the extension, and the server must never hold that power.
- Row-level security is forced on every table, so a plain `pg_dump` as the application role dumps nothing. Backups need a different role.
- Migrations are forward-only and core-foundation says "rollback = restore the pre-upgrade backup". TrueNAS has no pre-upgrade hook (verified in the TrueNAS middleware: the only pre-upgrade step is a user-config migration), so the backup must happen inside the stack.
- The master key is the one secret the database cannot recover. Losing it makes sealed data unreadable, so first run must make the operator save it.
- `server.public_url` must be `https` unless the host is loopback, which a LAN-only TrueNAS install hits at once.

This change turns those constraints into one tested deployment: two images plus a pinned database image, one canonical Compose file, a TrueNAS app definition that renders to the same stack, an upgrade path that cannot skip the backup, a restore path that is exercised in CI, and a release pipeline that signs everything it publishes.

## What Changes

- **Images.** `ghcr.io/cedricziel/stube` (the `stube` binary with the web shell and module bundles embedded, plus the PostgreSQL client tools and the runtime packages modules declare) and `ghcr.io/cedricziel/stube-ml` (the ML worker; models are not baked in). The database is the upstream `pgvector/pgvector` image pinned by digest: the TrueNAS app library accepts only a fixed list of Postgres images, which includes it. All images run as non-root, support a read-only root file system and are published for `linux/amd64` and `linux/arm64`.
- **Release pipeline.** One stack version, bumped by release-please from the workspace version. Images are built per architecture on native runners, merged, scanned, signed with keyless cosign, given SPDX SBOM and SLSA provenance attestations, and only then tagged. PR builds run the stack smoke test without publishing.
- **Compose.** `deploy/compose/compose.yaml` is the canonical stack (`db`, `upgrade` one-shot, `stube`, `ml-models` one-shot, `ml`, `backup`), with an optional TLS overlay. It is also the "Install via YAML" path on TrueNAS and the by-product for plain Docker hosts.
- **TrueNAS app.** A catalog app in the layout of `truenas/apps` (`app.yaml`, `ix_values.yaml`, `questions.yaml`, `templates/docker-compose.yaml`, test values) with questions for storage, read-only external storage mounts, public URL, SMTP, admin setup token and resources. TrueNAS 25.x cannot add third-party catalogs, so the app is submitted to the community train and the Compose file is the supported fallback. A parity check keeps both stacks equal.
- **First run.** `stube upgrade` provisions the application role, the backup role and the `vector` extension through an admin credential that only one-shot containers hold, and generates the database passwords. The server creates the master key (core-foundation) and the setup URL (identity). A new instance-admin endpoint reports whether the key backup was acknowledged; the Admin app (client-architecture) shows a banner until it is.
- **Upgrades.** `stube upgrade` plans the pending migrations, takes a pre-upgrade backup, then migrates. `stube serve` refuses to apply migrations to an existing database without a matching completed backup. Skipping releases is refused where expand/contract needs the intermediate release. Rollback restores the backup and runs the previous image.
- **Backup and restore.** `stube backup` and `stube restore` handle database (custom-format dump through a read-only `BYPASSRLS` role), key fingerprint and, optionally, the blob tree. A `backup` sidecar runs scheduled backups. On TrueNAS, recursive ZFS snapshots are the primary mechanism and the document says which datasets they must cover.
- **Health.** `stube healthcheck`, Compose healthchecks and `depends_on` conditions so nothing starts before its dependency is ready.
- **Smoke test.** A script brings the composed stack up in a throwaway project, drives setup, upload, backup, restore and an N-1 to N upgrade, and tears everything down. CI runs it on every PR; the `verify` skill runs it locally.

Placement: core. The concern is operating the whole instance, which every module's data depends on (Files, Photos, Music and the ML worker all land in the same database, blob tree and key). The new crate `stube-ops` (kind `core`) holds the operational commands and the admin endpoints. It adds no product feature and no module.

REST endpoints added:

- `GET /api/v1/admin/system` (`instance:admin`).
- `POST /api/v1/admin/system/key-backup-acknowledgement` (`instance:admin`, step-up, `Idempotency-Key`).

For backup health, Hub and web instance administrators can repeat the read-only GET `/api/v1/system/backup` or use an approved Hub MCP grant for `core_backup_status` to check the last success without touching host storage. Web Admin → Backups and Hub Settings → Backups show this report with offline recovery guidance. [#1826](https://github.com/cedricziel/stube/issues/1826) tracks the cross-client drill and remaining device evidence.

The admin endpoints above remain separate. `instance:admin` is never granted to MCP clients (mcp-host's `mcp-auth` spec), so these endpoints are REST-only, the same precedent core-foundation sets for module toggling and exports. Parity is stated as an explicit non-goal in the capability spec.

CLI added to the `stube` binary: `healthcheck`, `upgrade`, `backup {create,list,verify,prune,schedule}`, `restore`, `key {fingerprint,verify,print}`. `stube serve` stays the default when no subcommand is given.

CloudEvents: none emitted or consumed.

Standards and references:

- Compose Specification (healthcheck, `depends_on` conditions, `read_only`, `cap_drop`, volumes long syntax).
- OCI Image Specification annotations (`org.opencontainers.image.*`).
- Sigstore keyless signing (cosign) and GitHub artifact attestations with the SLSA provenance predicate and an SPDX SBOM (ISO/IEC 5962:2021). No SLSA level is claimed.
- Semantic Versioning 2.0.0; Conventional Commits (release-please).
- TrueNAS apps catalog format (`truenas/apps`, library 2.3.x as read on 2026-12-06): `app.yaml`, `ix_values.yaml`, `questions.yaml`, `templates/docker-compose.yaml`.
- PostgreSQL documentation: file system level backup (crash-consistent snapshots need data and WAL in one snapshot), `pg_dump`/`pg_restore`, `CREATE EXTENSION` privileges.
- RFC 9457 problem details and the IETF idempotency-key draft for the two endpoints (through api-gateway).

## Capabilities

### New Capabilities

- `container-images`: the two images and the pinned database image, their contents, user, labels, platforms and subcommands.
- `release-pipeline`: versioning, per-architecture builds, scanning, signing, attestations, tagging, release notes and the TrueNAS app bundle.
- `compose-deployment`: the canonical Compose stack, networks, hardening, ordering, health, secrets, the TLS overlay.
- `truenas-app`: the catalog app, its questions, storage mapping, external mounts, upgrade behaviour and distribution channel.
- `first-run-setup`: provisioning, generated credentials, master key creation and backup acknowledgement, the setup token and the admin system endpoints.
- `upgrades`: the upgrade command, the pre-upgrade backup gate, forward-only migrations, skipped-release refusal, version skew with the ML worker and rollback.
- `backup-restore`: backup sets, scheduled backups, retention, verification, restore, ZFS snapshot guidance and the consistency rules.
- `smoke-test`: the end-to-end stack test used by CI and the `verify` skill.

### Modified Capabilities

None (no specs exist yet).

## Non-goals

- Kubernetes, Helm, Nix, Unraid templates, Synology packages or any deployment target other than Compose and the TrueNAS app.
- High availability, multiple server replicas, external managed databases as a supported topology (a bring-your-own PostgreSQL 16+ with pgvector works through `stube upgrade` but is not tested in CI).
- TLS termination inside the TrueNAS app. The TrueNAS app expects an external HTTPS front end; only the Compose overlay ships Caddy.
- GPU acceleration for `stube-ml`.
- A separate `worker` container for jobs. The server runs every queue in-process; `stube worker` (jobs-and-events) is documented but not wired into the stack.
- Encrypting backups. Backup sets are plain files; the operator encrypts the destination (ZFS native encryption, restic, borg).
- Backing up external storage mounts. They are the household's own data, mounted read-only.
- Automatic submission to `truenas/apps`. The release publishes the bundle; a person submits it.
- Changing the module contract, any module, any client, the web shell or the ML worker's code. Where this change needs something from them, design.md lists it under "Cross-change needs".

## Impact

- New crate `server/crates/stube-ops` (kind `core`): CLI subcommands, instance state, admin endpoints, backup and restore driver. Depends on `stube-sdk` and `stube-db`. It shells out to `pg_dump`, `pg_restore` and `pg_isready` from the image.
- New `[ops]`, `[backup]` and `[upgrade]` configuration sections.
- New table `core.instance_state` (migration source `core/ops`).
- New top-level directories `deploy/` (compose, image, truenas, security, scripts) and `docs/operations/`.
- New workflows: `.github/workflows/release-images.yml` (reusable, called by CI and by release) and an image job in `ci.yml`. `release-please.yml` calls it after a release is created. `dependabot.yml` gains the `docker` ecosystem.
- `Makefile`: `make deploy-check` (parity, version coherence, `docker compose config`, TrueNAS template render) added to `make check`; `make smoke` runs the stack test.
- `.claude/skills/verify/SKILL.md` and `.claude/skills/stube-module/SKILL.md` are updated (stack mode; runtime package declarations).
- The OpenAPI document gains the two admin endpoints; the Dart client is regenerated.
