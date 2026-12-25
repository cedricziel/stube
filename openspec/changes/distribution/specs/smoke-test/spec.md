# Spec Delta: smoke-test

## Purpose

Defines the end-to-end test of the composed stack that CI runs on pull requests that build images and the `verify` skill runs before a change is reported done. It proves that the images start together, that first run, backup, restore and upgrade work, and that it leaves nothing behind.

## ADDED Requirements

### Requirement: One command runs the stack test

`make smoke` SHALL run `scripts/smoke/stack.sh`, which starts the canonical Compose stack from locally built or given images, runs the scenarios below in order, and removes everything it created. It SHALL take the image references from `STUBE_IMAGE`, `STUBE_ML_IMAGE` and `STUBE_DB_IMAGE` (defaulting to the pinned database image and the images built by `make images`) and a `SMOKE_TIER` of `quick` (no ML) or `full` (with ML models).

#### Scenario: Quick tier

- **WHEN** `make smoke` runs with `SMOKE_TIER=quick`
- **THEN** the `ml` and `ml-models` services are not started, the ML-dependent scenarios are reported as skipped, and the exit status is 0 when everything else passed

#### Scenario: Full tier

- **WHEN** `make smoke` runs with `SMOKE_TIER=full`
- **THEN** `ml-models` fetches and verifies the models (or reuses the cached models volume given by `SMOKE_MODELS_DIR`), and the ML scenarios run

### Requirement: The run is isolated and cleans up

The script SHALL use a unique Compose project name `stube-smoke-<random>`, a temporary directory outside the working tree for the environment file, the secret and any bind mount, a free host port bound to loopback, generated test credentials and a label on every resource. Cleanup SHALL run on success, failure and interruption and remove only resources carrying that label. The script SHALL never read or write the operator's own `.env`, volumes or Compose projects.

#### Scenario: Failure still cleans up

- **WHEN** a scenario fails
- **THEN** the script prints the failing step and the last 100 log lines of each unhealthy service, then removes all containers, networks, volumes and the temporary directory of the run

#### Scenario: Interrupted

- **WHEN** the script receives SIGINT during the upgrade scenario
- **THEN** cleanup removes the run's resources and exits 130

#### Scenario: Existing deployment untouched

- **WHEN** a production Stube stack runs on the same host under project `stube`
- **THEN** its containers, volumes and `.env` are unchanged after the smoke run

### Requirement: The run refuses a non-local Docker endpoint

The script SHALL refuse to run when the Docker endpoint is not local unless `SMOKE_ALLOW_REMOTE=1` is set.

#### Scenario: Remote endpoint refused

- **WHEN** `DOCKER_HOST` points to a remote host and `SMOKE_ALLOW_REMOTE` is unset
- **THEN** the script exits 2 without creating anything

### Requirement: First run works as documented

The scenario SHALL follow `docs/operations/first-run.md`: bring the stack up until `stube` is healthy; check `/healthz`, `/readyz`, `/.well-known/stube` (module list and `links.source`) and that `/` serves the web shell; check `/setup` without the token answers 404; create the administrator with the logged setup URL; sign in through the built-in OIDC provider with the password credential.

#### Scenario: Setup is single-use

- **WHEN** setup completed and `/setup?token=<same token>` is requested again
- **THEN** the response is 404

#### Scenario: Skipped acknowledgement

- **WHEN** the script is run with the acknowledgement step disabled by a fault-injection flag
- **THEN** the status check after it fails and the run fails

### Requirement: The first-run scenario covers the key backup acknowledgement

After sign-in the scenario SHALL read `GET /api/v1/admin/system` and see `key.backup.acknowledged: false`, run `stube key print`, store the output and run `stube key verify` on it, acknowledge, read the status again and see `true`, and check that no container environment holds a password.

#### Scenario: Acknowledgement round trip

- **WHEN** the scenario acknowledges the fingerprint it just verified
- **THEN** the status reports `key.backup.acknowledged: true` for that fingerprint

### Requirement: Household data survives restart and recreation

The scenario SHALL upload a small file and an image through the Files API (resumable upload), create a second household, confirm each household sees only its own file, then run `docker compose restart` and `docker compose up -d --force-recreate` and confirm both files download with the original bytes and the server reaches readiness within 120 seconds each time.

#### Scenario: Recreate containers

- **WHEN** all containers are removed and created again over the same volumes
- **THEN** the uploaded bytes download unchanged and the administrator can still sign in

#### Scenario: Cross-household isolation

- **WHEN** a member of the second household requests the first household's file
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Photos and semantic search work end to end in the full tier

In the full tier the scenario SHALL upload a photo, wait for the thumbnail and for the embedding job to finish, and run a semantic search whose expected top hit is the uploaded photo; it SHALL confirm the `ml` container made no outbound connection (its network is internal) and that `ml` reports `ready`.

#### Scenario: Semantic hit

- **WHEN** the fixture photo of a cat is uploaded and `search` is queried with `a photo of a cat`
- **THEN** the uploaded photo is among the first three results

#### Scenario: ML unavailable

- **WHEN** the `ml` container is stopped and a photo is uploaded
- **THEN** the upload succeeds, the thumbnail appears, the embedding job stays pending or retries, and `stube` stays healthy

### Requirement: Backup and restore round-trip is exercised

The scenario SHALL run `stube backup create --with-blobs`, `stube backup verify --deep`, then stop the stack, remove the `db` and `data` volumes (keeping `keys`), and run `stube restore`, start the stack, and confirm the administrator signs in, both households exist, and both uploaded files download with the original bytes. A second pass SHALL restore with the key absent and expect exit status 2.

#### Scenario: Round trip

- **WHEN** the restore completed into fresh volumes
- **THEN** the data checks pass and `stube restore` exited 0

#### Scenario: No key

- **WHEN** the `keys` volume is also removed and no `--key-file` is given
- **THEN** `stube restore` exits 2 and the database stays empty

#### Scenario: Corrupted set

- **WHEN** one byte of the dump is changed
- **THEN** `stube backup verify` exits 3 and `stube restore` refuses to use the set

### Requirement: Upgrade from the previous release is exercised

The scenario SHALL start the stack from the previous release's images (`SMOKE_PREVIOUS_VERSION`, the newest release tag older than the workspace version; skipped with a note when none exists), upload data, switch to the images under test, run `docker compose up -d`, and confirm the `upgrade` one-shot exited 0, a complete `pre-upgrade` set exists, the data is intact and `GET /api/v1/admin/system` reports no pending migrations.

#### Scenario: Upgrade

- **WHEN** the stack moves from the previous release to the build under test
- **THEN** the `upgrade` container exited 0 before `stube` started, and the pre-upgrade set's `manifest.json` has `status: "complete"`

#### Scenario: Oldest supported release

- **WHEN** `deploy/upgrade-from.txt` names an oldest supported release that differs from the previous one
- **THEN** the same upgrade scenario runs from it on the nightly schedule

### Requirement: The upgrade guard and rollback are exercised

A second pass SHALL start the images under test alone against the old database and expect the server to refuse with the guard error. A third pass SHALL restore the pre-upgrade set, start the previous images and confirm the data written before the upgrade is intact.

#### Scenario: Guard

- **WHEN** `stube` is started alone on the new image against the old database
- **THEN** it exits 1 with the message naming `stube upgrade` and applies no migration

#### Scenario: Rollback

- **WHEN** the pre-upgrade set is restored and the previous images started
- **THEN** the previous release is healthy and data written before the upgrade downloads unchanged

### Requirement: Key loss and misconfiguration fail loudly

The scenario SHALL delete the key file in a stopped stack and confirm the server refuses to start with the error naming `server.master_key_file`; set a plain-HTTP non-loopback public URL and confirm the refusal naming `server.public_url`; and set the administrator password variable on the server and confirm the refusal naming `ops.admin_password`.

#### Scenario: Key deleted

- **WHEN** `master.key` is deleted and the stack started
- **THEN** `stube` exits non-zero and its log names `server.master_key_file`

### Requirement: CI runs the smoke test and publishes nothing

CI SHALL run the quick tier on every pull request selected for an image build by the release pipeline, the full tier on pushes to `main` and nightly, and the release workflow SHALL run the full tier against the merged images before tagging. A failing smoke test SHALL fail the required `ci` check.

#### Scenario: Pull request

- **WHEN** a pull request changes `deploy/compose/compose.yaml`
- **THEN** the `smoke` job runs the quick tier and the `ci` check depends on it

#### Scenario: Release gate

- **WHEN** the publish job has merged the images and the full-tier smoke test fails
- **THEN** no tag is applied and the job fails

### Requirement: The verify skill covers the stack

`.claude/skills/verify/SKILL.md` SHALL describe a "stack" mode that runs `make smoke` with `SMOKE_TIER=quick` on a free port in a throwaway project and cleans up, in addition to the existing server-only mode, and SHALL state that the skill never touches an existing Compose project.

#### Scenario: Skill run

- **WHEN** the verify skill's stack mode is followed on a clean checkout with Docker
- **THEN** it ends with `smoke: ok` and no container, network or volume with the run label remains

### Requirement: A household can recover after losing the source machine

The portable drill SHALL remove the disposable source database, data and
keys before provision on the replacement, retaining the scheduled set and
a separate key copy. The drill SHALL use only synthetic data.

#### Scenario: An invited member still sees only shared originals

- **WHEN** the administrator restores a household with two members, a shared file, a private file and a photo album
- **THEN** the owner can download identical originals and see the same album contents, and the invited member can read the shared file but receives 404 for the private one
