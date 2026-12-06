# Spec Delta: truenas-app

## Purpose

Defines the Stube app for TrueNAS SCALE: where its definition lives and how it reaches users, the questions the installer answers, how answers become storage, network and configuration, and how upgrades and rollbacks behave on TrueNAS. The app renders the same stack as the canonical Compose file.

## ADDED Requirements

### Requirement: The app definition follows the truenas/apps catalog layout

`deploy/truenas/ix-dev/community/stube/` SHALL contain `app.yaml`, `ix_values.yaml`, `questions.yaml`, `README.md`, `templates/docker-compose.yaml` and `templates/test_values/basic-values.yaml`, so the directory can be copied unchanged into `ix-dev/community/` of `truenas/apps`. The template SHALL use the catalog's Python/Jinja library (`Render`, the `perms` and `postgres` helpers).

#### Scenario: Required files present

- **WHEN** `make deploy-check` lists `deploy/truenas/ix-dev/community/stube/`
- **THEN** all six required paths exist, and it fails naming any that is missing

#### Scenario: Version fields

- **WHEN** a pull request changes any file in the directory
- **THEN** `make deploy-check` requires `version` in `app.yaml` to differ from the version on `main`, and `app_version` to equal the workspace version

### Requirement: The app metadata is complete and versioned

`app.yaml` SHALL set `name: stube`, `train: community`, `title`, `app_version` equal to the stack version, `version` (the catalog's own semantic version, bumped on every change to the directory), `lib_version`, `run_as_context` entries for the application user and the database, `host_mounts`, `sources` and `changelog_url`.

#### Scenario: Metadata fields

- **WHEN** `make deploy-check` reads `app.yaml`
- **THEN** every listed field is present and `train` equals the parent directory name

### Requirement: The app is rendered and tested with the catalog's own tooling in CI

CI SHALL check out `truenas/apps` at a commit pinned in `deploy/truenas/catalog-ref.txt`, copy the app directory into its `ix-dev/community/`, and run its render and test scripts (`ci.py --render-only` with every file in `templates/test_values/`, then the metadata and port-uniqueness checks). The pinned commit SHALL be updated by Dependabot-style pull requests the maintainers review, never automatically on release.

#### Scenario: Render passes

- **WHEN** CI runs the render with `basic-values.yaml`
- **THEN** it produces a Compose document that passes `docker compose config`

#### Scenario: Port collision

- **WHEN** the default web port equals a port used by another catalog app at the pinned commit
- **THEN** the port validation script fails the job

#### Scenario: Questions without test values

- **WHEN** a question is added and no test values file covers it
- **THEN** `make deploy-check` fails naming the question's variable

### Requirement: The app renders the same stack as Compose

The rendered stack SHALL contain the services `db`, `upgrade`, `stube`, `ml-models`, `ml` and `backup`, with the same images, volume paths, environment keys, health check commands, `depends_on` conditions, `read_only` settings and network isolation as `deploy/compose/compose.yaml`. `scripts/check-deploy-parity.py` SHALL fail on any difference not listed in `deploy/truenas/parity-exceptions.yaml`, which MAY list the `perms` helper and the library's database upgrade helper.

#### Scenario: Parity

- **WHEN** the parity check compares the rendered basic values with `compose.yaml`
- **THEN** it reports no difference outside the exceptions file

#### Scenario: Drift

- **WHEN** the TrueNAS template omits `cap_drop` for the `ml` service
- **THEN** the parity check fails naming the service and the setting

### Requirement: Third-party catalogs are not assumed

TrueNAS SCALE 25.x installs apps only from the official catalog trains. The documentation SHALL present two install paths: the community-train app once accepted into `truenas/apps`, and Install via YAML with the released `compose.yaml`, which needs no catalog and is tested by the same smoke test.

#### Scenario: Install via YAML

- **WHEN** the released `compose.yaml` (with its `.env` values inlined) is pasted into Install via YAML on TrueNAS
- **THEN** the stack starts without the catalog, and the document lists which questions the catalog app would have asked (public URL, storage paths, SMTP) as the variables to set

### Requirement: The documentation does not overstate availability

The documentation SHALL NOT claim that the community app is available until it is merged into `truenas/apps`, and SHALL state that the TrueNAS team may reject or change it.

#### Scenario: Document honesty

- **WHEN** `docs/operations/truenas.md` is read before the app is merged upstream
- **THEN** it names Install via YAML as the supported path and says the catalog submission is pending

### Requirement: Questions collect only what an installer must decide

`questions.yaml` SHALL define seven groups: **App Configuration** (`public_url`, `setup_token`, `db_admin_password`, `config_file`, `additional_envs`), **User and Group Configuration** (`run_as`), **Network Configuration** (`web_port`, `trusted_proxies`), **Mail and Notifications**, **Photos**, **Storage Configuration** and **Resources Configuration**. Each question SHALL have a label and help text, and every secret SHALL be `private: true`.

#### Scenario: Group set

- **WHEN** the rendered questions are listed
- **THEN** exactly the seven groups above exist and every secret question is private

### Requirement: The app asks for one database secret and no cryptographic key

The app SHALL ask for exactly one database secret, `db_admin_password` (required, at least 20 characters), because the catalog's PostgreSQL helper needs it at render time. It SHALL NOT ask for the application or backup role passwords, the master key or any other cryptographic secret.

#### Scenario: Only one database secret

- **WHEN** `questions.yaml` is searched for `password`
- **THEN** the only matches are `db_admin_password` and `smtp.password`, and no question asks for the master key or the application role's password

#### Scenario: Short admin password

- **WHEN** `db_admin_password` has 12 characters
- **THEN** the question schema rejects it and the render fails naming `db_admin_password`

### Requirement: The public URL must be HTTPS and consistent

The template SHALL fail rendering with a message naming `public_url` when the value is not an absolute `https` URL without path, query or fragment, or is `localhost`, a loopback address or a bare IP address. It SHALL set `STUBE_SERVER__PUBLIC_URL` to the value and SHALL open the app portal at that URL. The app description SHALL state that TrueNAS provides no HTTPS front end for the app and that the URL must be served by a reverse proxy or tunnel the operator runs.

#### Scenario: Plain HTTP

- **WHEN** `public_url` is `http://truenas.local:30105`
- **THEN** the render fails naming `public_url` and stating `https` is required

#### Scenario: Valid URL

- **WHEN** `public_url` is `https://stube.example.org`
- **THEN** `STUBE_SERVER__PUBLIC_URL` equals it and the portal link opens it

#### Scenario: Bare IP

- **WHEN** `public_url` is `https://192.168.1.10`
- **THEN** the render fails naming `public_url` (passkeys and OIDC need a host name)

### Requirement: The setup token can be preset and is never stored after use

When `setup_token` is non-empty, the template SHALL pass it to the server as `STUBE_IDENTITY__SETUP_TOKEN` and SHALL reject values shorter than 22 characters or containing characters outside the URL-safe set. When empty, the server generates one and logs the setup URL; the app notes SHALL tell the installer to read it in the app's logs. The notes SHALL tell the installer to clear the field after setup, and the server SHALL ignore it once an administrator exists.

#### Scenario: Short token

- **WHEN** `setup_token` has 10 characters
- **THEN** the render fails naming `setup_token` and the minimum length

#### Scenario: Empty token

- **WHEN** `setup_token` is empty
- **THEN** no `STUBE_IDENTITY__SETUP_TOKEN` variable is rendered and the server logs the setup URL

### Requirement: Storage maps to the same five volumes with the right permissions

Each of the five storage questions SHALL default to `ix_volume` and accept `host_path`, mounted at the Compose container paths. A `perms` helper SHALL set ownership of `data`, `keys`, `backups` and `models` to the configured user before any other container starts; PostgreSQL's storage SHALL use the library helper (uid 999).

#### Scenario: Default storage

- **WHEN** the app is installed with defaults
- **THEN** all five storages are ix_volumes and `perms` runs once and completes before `db` and `stube` start

#### Scenario: Data on a host path

- **WHEN** `storage.data` is a host path dataset
- **THEN** the template mounts it at `/data` and applies permissions only when the installer enabled auto permissions or an ACL

#### Scenario: Wrong owner

- **WHEN** the host path is owned by root with mode 0755 and the app runs as 568 without permission fix-ups
- **THEN** the server's own startup error names `blobs.path` as not writable, and the app notes explain the fix

### Requirement: Storage guidance matches the backup rules

The app description SHALL state that `data` is expected to be a large dataset and SHOULD be a host path, and that `db`, `data` and `keys` must be snapshotted together (backup-restore).

#### Scenario: Description content

- **WHEN** the rendered app notes are read
- **THEN** they contain the host-path recommendation and the snapshot-together rule

### Requirement: External storage mounts are read-only and never altered

`storage.external_mounts` SHALL be a list of `{id, host_path, households}` with `id` matching `^[a-z0-9][a-z0-9-]{0,23}$` and `households` an optional list. Each host path SHALL be mounted read-only at `/external/<id>` and exposed to the server as the matching `[modules.files.external_mounts]` entry through environment variables. The template SHALL NOT run a `perms` action, set an ACL, create the path or change ownership on an external mount, and SHALL offer no read-write option.

#### Scenario: Mounted read-only

- **WHEN** an entry `{id: "nas", host_path: "/mnt/tank/media"}` is configured
- **THEN** the rendered `stube` service has a bind of `/mnt/tank/media` at `/external/nas` with `read_only: true`, and no `perms` action references that path

#### Scenario: Overlap

- **WHEN** one external path is `/mnt/tank/media` and another is `/mnt/tank/media/photos`
- **THEN** the render fails naming both paths

#### Scenario: Overlap with app storage

- **WHEN** an external path contains the host path chosen for `storage.data`
- **THEN** the render fails naming both

#### Scenario: Households listed

- **WHEN** an entry has `households: ["<id>"]`
- **THEN** the rendered `stube` service has the mount's `HOUSEHOLDS` variable as a JSON array with that id

#### Scenario: Id would break the variable name

- **WHEN** an entry has id `a--b`, which maps to `A__B` and would be read as a path separator
- **THEN** the render fails naming the id

#### Scenario: Bad id

- **WHEN** an entry has id `My_NAS`
- **THEN** the question schema rejects it and the template fails if it is passed anyway

#### Scenario: No household access by default

- **WHEN** an external mount is configured and the server starts
- **THEN** no household can use the mount until an instance admin allows it through files' admin endpoint or the entry lists households

#### Scenario: Write attempt

- **WHEN** a process in the `stube` container tries to write under `/external/nas`
- **THEN** the write fails with "read-only file system"

### Requirement: Unsafe external mount layouts fail rendering

The template SHALL fail rendering when an external path equals, contains or lies inside another external path or any of the five app storage paths, or when two ids are equal.

#### Scenario: Duplicate ids

- **WHEN** two entries have id `nas`
- **THEN** the render fails naming the id

### Requirement: Mail settings become the mail provider's configuration

When `smtp.enabled` is true, the template SHALL pass the answers to the mail provider's configuration keys through `STUBE_*` environment variables (names defined by notifications-and-outbound; see design "Cross-change needs"), the password as a secret file, and SHALL require `host`, `port` and `from`. When false, no mail variable is rendered.

#### Scenario: SMTP enabled

- **WHEN** SMTP is enabled with host, port 587, `starttls`, username, password and from address
- **THEN** the rendered `stube` service has the mail variables and the password is delivered as a file, not as an environment value

#### Scenario: Missing from address

- **WHEN** SMTP is enabled and `from` is empty
- **THEN** the render fails naming `smtp.from`

### Requirement: Photo intelligence is a question with three answers

`photo_intelligence.mode` SHALL accept `off`, `default` and `quality` (default `default`) and SHALL produce the same services, commands and settings as `STUBE_ML_PROFILE` in the Compose stack. With `off` the template SHALL NOT render `ml` or `ml-models`. The token SHALL come from `stube upgrade`, never from a question.

#### Scenario: Off

- **WHEN** the mode is `off`
- **THEN** the rendered document has no `ml` or `ml-models` service and `stube` has `clip_model` and `face_model` of `none`

#### Scenario: Quality

- **WHEN** the mode is `quality`
- **THEN** `ml-models` runs `fetch-models --models quality` and `stube` receives the quality model keys

### Requirement: Web push, extra CA and a configuration file are optional answers

`notifications.web_push.enabled` and `.contact` SHALL map to `STUBE_NOTIFY__WEB_PUSH__ENABLED` and `__CONTACT`. `extra_ca_file` and `config_file` SHALL be optional host files mounted read-only at `/etc/stube/`, with `STUBE_HTTP_OUTBOUND__EXTRA_CA_FILE` and `STUBE_CONFIG` set. The README SHALL name `config_file` as the way to set TOML-only options such as `private_allow`.

#### Scenario: Config file

- **WHEN** `config_file` is a host file
- **THEN** it is mounted read-only at `/etc/stube/stube.toml`, no `perms` action touches it and `STUBE_CONFIG` names it

#### Scenario: Web push without contact

- **WHEN** web push is enabled and `contact` is empty
- **THEN** the render fails naming `notifications.web_push.contact`

### Requirement: Containers meet the catalog's rules and Stube's hardening

Every service SHALL run as a non-root user (`run_as` for Stube services, 999 for the database) and set `no-new-privileges`. `upgrade`, `stube`, `ml-models`, `ml`, `backup` and `geo-data` SHALL drop all capabilities and set a read-only root file system with a `/tmp` tmpfs. Images SHALL be pinned by version and digest in `ix_values.yaml` under keys ending in `image`.

#### Scenario: Audit

- **WHEN** `make deploy-check` inspects the rendered document
- **THEN** no service is privileged, uses the host network or runs as root other than the `perms` helper

#### Scenario: Unpinned image

- **WHEN** an `ix_values.yaml` image has no digest
- **THEN** `make deploy-check` fails naming the key

### Requirement: Resource limits have defaults and ML is optional to size up

`stube` SHALL default to 2 CPUs and 2048 MB and `ml` to 2 CPUs and 4096 MB, both adjustable. The `ml-models` one-shot SHALL be limited like a helper container.

#### Scenario: Defaults

- **WHEN** the app is rendered with defaults
- **THEN** `deploy.resources.limits` of `stube` is 2 CPUs and `2048M`, and of `ml` 2 CPUs and `4096M`

### Requirement: Upgrades run the backup before the migration

On a TrueNAS app upgrade the middleware stops the app, snapshots its ix_volumes and recreates the containers in dependency order, so the `upgrade` one-shot SHALL take the pre-upgrade backup and migrate before `stube` starts. Any change that renames or removes a question SHALL ship an `app_migrations.yaml` entry that converts the stored answers.

#### Scenario: Upgrade runs the backup first

- **WHEN** the installed app is upgraded to a version with new migrations
- **THEN** the container order is `perms`, `db`, `upgrade` (backup then migrate), `stube`, and a complete pre-upgrade set exists in the `backups` storage before the first migration

#### Scenario: Renamed question

- **WHEN** a release renames `public_url` to `server.public_url`
- **THEN** the release contains an `app_migrations.yaml` entry and the render test with the old answers' fixture passes after migration

### Requirement: Rollback documentation matches what TrueNAS restores

The documentation SHALL state that ix_volume snapshots are taken by TrueNAS and host paths are not by default; that a TrueNAS rollback returns ix_volumes to the snapshot, which is complete only when `db` and `keys` are ix_volumes; and that with a host-path `db` the rollback also needs `stube restore` of the pre-upgrade set.

#### Scenario: Rollback with host-path database

- **WHEN** the installer rolls the app back to the previous version and `storage.db` is a host path
- **THEN** the older server refuses to start with the "database newer than binary" error, and the notes tell the installer to run `stube restore` with the pre-upgrade set

### Requirement: The release produces the app bundle with digests filled in

The publish job SHALL render `ix_values.yaml` with the released tags and digests and attach the directory as `stube-truenas-app-<version>.tar.gz`, as release-pipeline specifies.

#### Scenario: Bundle content

- **WHEN** the bundle is extracted
- **THEN** `app.yaml` has `app_version` equal to the release version, and every image in `ix_values.yaml` carries the release digests
