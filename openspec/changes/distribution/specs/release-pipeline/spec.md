# Spec Delta: release-pipeline

## Purpose

Defines how a Stube release is versioned, built, checked, signed and published, so that an operator can verify that an image tag came from this repository's release workflow and was not changed afterwards.

## ADDED Requirements

### Requirement: One version identifies the whole stack

The stack version SHALL be the Cargo workspace version that release-please maintains. The server image, the ML image, the Compose file's default `STUBE_VERSION`, the TrueNAS app's `app_version` and every release asset SHALL carry that version. `make deploy-check` SHALL fail when they disagree.

#### Scenario: Version drift

- **WHEN** `deploy/truenas/.../app.yaml` has `app_version: 0.2.0` and the workspace version is `0.3.0`
- **THEN** `make deploy-check` fails naming both files and both values

#### Scenario: Release PR bumps everything

- **WHEN** release-please opens a release PR for `0.3.0`
- **THEN** the PR changes the workspace version, `deploy/compose/.env.example`, the TrueNAS `app_version` and `version`, through release-please `extra-files`, and `make check` passes on it

### Requirement: Publishing runs inside the release workflow

The image publish job SHALL run in the same workflow run as release-please, gated on `release_created`, because events created with the default `GITHUB_TOKEN` do not start other workflows. It SHALL also be runnable by `workflow_dispatch` with a release tag, and re-running it for a tag SHALL be idempotent: it reuses a digest that is already signed and attested and re-signs nothing.

#### Scenario: Release created

- **WHEN** release-please creates release `v0.3.0`
- **THEN** the publish job starts in that run with `tag_name` `v0.3.0` and checks out that tag

#### Scenario: No release created

- **WHEN** a push to `main` only updates the release PR
- **THEN** the publish job is skipped

#### Scenario: Re-run

- **WHEN** the publish job is re-run for a tag whose images are already published, signed and attested
- **THEN** it finishes successfully without pushing a new digest or changing any tag

### Requirement: Images are built natively per architecture and merged

The publish job SHALL build each image once per platform on a runner of that architecture, push each result by digest without a tag, and create the multi-architecture index from those digests. It SHALL NOT emulate another architecture. BuildKit's built-in `provenance` and `sbom` attestations SHALL be disabled so that the index contains only runnable manifests; attestations are produced as described below.

#### Scenario: Two platform jobs and a merge

- **WHEN** the publish job runs for a release
- **THEN** it runs one build per image and platform on a native runner, followed by one merge step per image that produces an index of exactly those two digests

#### Scenario: No attestation manifests in the index

- **WHEN** the index of a released image is inspected
- **THEN** it contains no `unknown/unknown` platform entry

### Requirement: Main publishes an edge image

After CI passes on a push to `main`, a workflow SHALL build the server image natively for `linux/amd64` and `linux/arm64` through the same reusable workflow, run the image tests on each native runner, push each by digest and tag the merged index `edge` and `sha-<commit>`. `edge` is neither scanned nor signed and SHALL never be a version, minor, major or `latest` tag.

#### Scenario: Push to main

- **WHEN** a commit lands on `main`
- **THEN** `ghcr.io/cedricziel/stube:edge` resolves to an index of exactly the `linux/amd64` and `linux/arm64` manifests built from that commit

### Requirement: Nothing is tagged before it is scanned, signed and attested

The publish job SHALL order its steps: push by digest, merge, vulnerability scan of the index, SBOM, signing and attestation of the index digest, and only then apply the tags (`<version>`, `<major>.<minor>`, `<major>` for versions at or above 1.0, and `latest` for stable releases). A failure in any earlier step SHALL leave no tag pointing at an unsigned image.

#### Scenario: Scan fails

- **WHEN** the scan finds a fixable HIGH or CRITICAL vulnerability that has no entry in `deploy/security/accepted.yaml`
- **THEN** the job fails before signing and no tag is created for any image of this release

#### Scenario: Signing fails

- **WHEN** signing the server image fails
- **THEN** no tag is applied to any image of this release

#### Scenario: Pre-release

- **WHEN** the tag is `v1.0.0-rc.1`
- **THEN** only `1.0.0-rc.1` is applied, and not `1.0`, `1` or `latest`

### Requirement: Accepted vulnerabilities are explicit and expire

`deploy/security/accepted.yaml` SHALL list each accepted finding with its identifier, affected image, reason and an expiry date. The scan step SHALL treat an expired entry as absent.

#### Scenario: Expired exception

- **WHEN** an entry expired yesterday and the vulnerability is still present
- **THEN** the scan fails naming the identifier

#### Scenario: Entry without reason

- **WHEN** an entry has no `reason`
- **THEN** `make deploy-check` fails naming the identifier

### Requirement: Images are signed keylessly and verifiable

Each published index digest SHALL be signed with cosign keyless signing (Sigstore, GitHub OIDC), by digest and never by tag. The signing identity SHALL be this repository's release workflow (`release-please.yml`) run on `main`, or on a release tag for a manual re-run. No long-lived signing key SHALL exist.

#### Scenario: Verify a release

- **WHEN** an operator runs `cosign verify` with the documented identity and issuer `https://token.actions.githubusercontent.com` against `ghcr.io/cedricziel/stube@sha256:<digest>`
- **THEN** verification succeeds

#### Scenario: Image from a fork or a branch

- **WHEN** an image with the same name is signed by another workflow identity
- **THEN** verification with the documented identity fails

### Requirement: The verification commands are documented and tested

The release notes and `docs/operations/verify-images.md` SHALL give the verification command with the certificate identity and issuer. The publish job SHALL run the documented commands against its own output as its last step and fail when they fail.

#### Scenario: Documentation tested

- **WHEN** the publish job finishes signing
- **THEN** it runs the documented `cosign verify` and `gh attestation verify` commands for each image digest and fails the job if either fails

### Requirement: Each image has an SBOM and a provenance attestation

For each image the publish job SHALL attach a GitHub artifact attestation with the SLSA build-provenance predicate and a second with an SPDX SBOM predicate, both pushed to the registry next to the image. The Rust binary SHALL be built with `cargo auditable` so the dependency tree is recoverable from the binary. The documentation SHALL NOT claim a SLSA level.

#### Scenario: Verify attestations

- **WHEN** an operator runs `gh attestation verify oci://ghcr.io/cedricziel/stube@sha256:<digest> -R cedricziel/stube`
- **THEN** it reports the build provenance, and with the SPDX predicate type it reports the SBOM

#### Scenario: Dependencies in the binary

- **WHEN** `cargo audit bin` runs on the `stube` binary extracted from the image
- **THEN** it reads the embedded dependency list

### Requirement: Release notes name the images and how to verify them

The release body SHALL start with the release-please changelog and SHALL append an "Images" section listing, for each image, the tags, the index digest and the verification command, and the pinned database image from `versions.toml`. The release SHALL attach `compose.yaml`, `.env.example` and the TrueNAS app directory as a single archive with the digests filled in.

#### Scenario: Digests in the release

- **WHEN** the publish job completes
- **THEN** the release body lists the digest of each image and the attached `compose.yaml` references the same digests

### Requirement: The release job does not publish to the TrueNAS catalog

The release SHALL attach the rendered TrueNAS app directory as an asset and SHALL NOT push, open pull requests against or otherwise write to `truenas/apps`. Submission is a manual, reviewed step.

#### Scenario: No outward write

- **WHEN** the publish job runs
- **THEN** its token has no write access outside this repository and its packages, and no step contacts `truenas/apps`

### Requirement: Pull requests build and test without publishing

For pull requests affecting the server build, embedded web assets, deployment or image validation, CI SHALL build the two Stube images for `linux/amd64` without pushing, run the stack smoke test against them and the pinned database image, and run the scan. Ordinary pull requests with no affected image inputs SHALL skip the image build. Release validation and changes with unclassified inputs SHALL retain the build.

#### Scenario: PR build

- **WHEN** a pull request changes server production code, embedded web code or deployment inputs
- **THEN** CI builds the images, runs `make smoke` and fails the required check if either fails

#### Scenario: Client-only change

- **WHEN** an ordinary pull request only edits a Flutter screen
- **THEN** CI skips the image build and stack smoke test

#### Scenario: No registry write from a PR

- **WHEN** CI runs for a pull request
- **THEN** the job has `packages: read` only and pushes nothing

### Requirement: Workflows pin their dependencies

Every action in the release and image workflows SHALL be pinned to a full commit SHA with the version as a trailing comment, and the workflow permissions SHALL be the minimum each job needs (`id-token: write`, `attestations: write` and `packages: write` only in the signing and push jobs).

#### Scenario: Unpinned action

- **WHEN** a workflow step uses `actions/checkout@v7`
- **THEN** `make deploy-check` fails naming the file and line
