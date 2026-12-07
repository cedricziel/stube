# Spec Delta

## Purpose

Defines how an instance administers storage sources — credentials, protocol, egress, per-household attachment, health and scanning — for local paths, SMB, NFS and WebDAV.

## ADDED Requirements

### Requirement: Source configuration

An instance admin SHALL create a source by choosing a protocol (`local`, `smb`, `nfs`, `webdav`), its connection parameters and a display name, and the server SHALL validate the configuration before saving it.

#### Scenario: Valid SMB source
- **WHEN** an instance admin posts `{kind:"smb", host:"nas.lan", share:"media", username:"stube", secret:<sealed>}` with a successful test
- **THEN** the source is stored with status `ready` and a generated UUIDv7 id

#### Scenario: Unreachable host is rejected
- **WHEN** the test connection fails
- **THEN** the response is problem `urn:stube:problem:storage:unreachable` with status 422 and nothing is stored

#### Scenario: Unknown protocol
- **WHEN** `kind` is not one of the four supported values
- **THEN** the response is problem `urn:stube:problem:validation` with status 400 and a pointer to `/kind`

#### Scenario: Non-admin is denied
- **WHEN** a household member without instance admin tries to create, edit or delete a source
- **THEN** the response is problem `urn:stube:problem:forbidden` with status 403

### Requirement: Credentials are sealed and never returned

Source secrets SHALL be encrypted with the instance key, SHALL never appear in any response, log, event or trace, and SHALL be redacted in errors.

#### Scenario: Listing redacts the secret
- **WHEN** an admin reads a source
- **THEN** the response contains `has_secret: true` and no credential material

#### Scenario: Error does not echo the password
- **WHEN** the provider rejects the credentials
- **THEN** the problem detail names the host and user but never the password

#### Scenario: Rotating the secret
- **WHEN** an admin replaces the credential and tests successfully
- **THEN** the new sealed value is stored, the old one is overwritten, and the source returns to `ready`

### Requirement: Step-up for source mutations

Every mutating storage-source request — create, edit, delete, test, attach, detach, rescan and secret rotation — SHALL require a first-party client with an authentication time within ten minutes, and SHALL answer `401 urn:stube:problem:step-up-required` otherwise.

#### Scenario: Stale admin session is stopped
- **WHEN** the holder of an admin refresh family authenticated more than ten minutes ago calls `POST /api/v1/storage/sources/{id}/test`
- **THEN** the response is 401 with problem `urn:stube:problem:step-up-required`, no connection is attempted and no stored secret is sent anywhere

#### Scenario: Every mutation is covered
- **WHEN** a stale admin token calls create, edit, delete, attach, detach or rescan
- **THEN** each answers 401 `step-up-required` and no state changes

#### Scenario: Fresh step-up succeeds
- **WHEN** the same admin completes step-up and retries within ten minutes
- **THEN** the request proceeds under the normal instance-admin checks

### Requirement: Retargeting requires a new secret

When a request changes the connect target (host, export or URL) and does not submit a new secret, the server SHALL reject it and SHALL NOT present the stored secret to the new target.

#### Scenario: Target change without secret
- **WHEN** an admin PATCHes `host` from `nas-a` to `nas-b` without supplying a new secret
- **THEN** the response is 400 with problem `urn:stube:problem:storage:secret-required`, the source keeps its old target, and no connection to `nas-b` is made

#### Scenario: Target change with secret
- **WHEN** the same PATCH includes a new secret and passes step-up
- **THEN** the new secret is sealed, the target is updated, and the test runs against `nas-b` only after the check

#### Scenario: Worker never trusts a stale target
- **WHEN** a source's target changed and the new secret has not been verified
- **THEN** the source status is `secret-required`, reads fail with `urn:stube:problem:storage:unavailable`, and the worker does not authenticate

### Requirement: Egress policy

The connector worker SHALL make outbound connections only to configured hosts, SHALL block cloud metadata addresses, and SHALL verify TLS by default.

#### Scenario: Metadata address is refused
- **WHEN** a source host resolves to `169.254.169.254` or another known metadata address
- **THEN** the connection is refused with `urn:stube:problem:storage:forbidden` and status 403

#### Scenario: Private ranges are allowed
- **WHEN** the source host is `192.168.178.6` or another private address
- **THEN** the connection is allowed, because homelab sources are the point

#### Scenario: Redirect is not followed
- **WHEN** a WebDAV endpoint answers with a redirect to another host
- **THEN** the connector refuses to follow it with `urn:stube:problem:storage:refused-redirect`

#### Scenario: Self-signed certificate
- **WHEN** the source is WebDAV with a self-signed certificate and the admin has not pinned its CA
- **THEN** the test fails with `urn:stube:problem:storage:tls` and the source is not stored

### Requirement: Per-household attachment

An instance admin SHALL attach a source to one or more households, and members of those households SHALL see it read-only; other households SHALL not see it.

#### Scenario: Attach creates a folder
- **WHEN** an admin attaches source `media` into a household folder `Media`
- **THEN** a folder `Media` is created, the source status is `scanning`, and members who can view the parent can browse it after the scan

#### Scenario: Other household is denied
- **WHEN** a member of a household the source is not attached to reads it
- **THEN** the response is `urn:stube:problem:not-found` with status 404

#### Scenario: Household admin cannot attach
- **WHEN** a household owner without instance admin calls attach
- **THEN** the response is `urn:stube:problem:forbidden` with status 403

#### Scenario: Retried attach is idempotent
- **WHEN** the same attach request is retried with the same `Idempotency-Key`
- **THEN** the stored 201 is returned and exactly one attachment exists

#### Scenario: Detach leaves remote data untouched
- **WHEN** an admin detaches a source from a household
- **THEN** the indexed rows for that attachment are removed, the remote share is unchanged, and a rescan cannot resurrect them

### Requirement: Health, status and scanning

The server SHALL track source health (`ready`, `scanning`, `unavailable`, `forbidden`, `tls`, `secret-required`), expose it over REST, and scan on attach, on schedule and on demand.

#### Scenario: Status reflects a failed host
- **WHEN** the host stops answering during a scan
- **THEN** the status becomes `unavailable`, the last error is stored without secrets, and retries back off

#### Scenario: Manual rescan
- **WHEN** an instance admin calls `POST /api/v1/storage/sources/{id}/rescan`
- **THEN** the response is 202, one scan job is queued, and a retried request with the same `Idempotency-Key` does not queue a second

#### Scenario: Scheduled scan
- **WHEN** `scan_interval` elapses
- **THEN** a scan runs and the source's change cursor advances

#### Scenario: Non-admin rescan is denied
- **WHEN** a household member calls rescan
- **THEN** the response is `urn:stube:problem:forbidden` with status 403

### Requirement: Protocol support matrix

The implementation SHALL support SMB 3.1.1 or newer, NFSv4.1, WebDAV per RFC 4918 and local paths, and SHALL NOT support SMB1.

#### Scenario: SMB1 is refused
- **WHEN** an SMB host offers only SMB1
- **THEN** the test fails with `urn:stube:problem:storage:protocol-unsupported` and names the minimum version

#### Scenario: NFS export
- **WHEN** an admin configures `nfs` with `host`, `export` and `version: "4.1"`
- **THEN** the test mounts read-only and lists the export root

#### Scenario: WebDAV collection
- **WHEN** an admin configures a WebDAV URL with Basic credentials over TLS
- **THEN** the test PROPFINDs the collection and reports depth 1 entries

#### Scenario: Local path remains supported
- **WHEN** a source uses `kind: "local"` with an absolute path inside the container
- **THEN** it behaves as the existing host-path mount, read-only

### Requirement: REST and MCP parity for listing

The non-secret source listing SHALL be available over REST and as the MCP tool `core_storage_sources`, returning the same result for the same caller.

#### Scenario: Same caller, two paths
- **WHEN** an admin lists sources over REST and calls `core_storage_sources`
- **THEN** both return the same ids, kinds, statuses and attachment counts

#### Scenario: Member sees only attached sources
- **WHEN** a member calls either path
- **THEN** only sources attached to their household are returned

#### Scenario: MCP cannot mutate
- **WHEN** a caller looks for an MCP tool that creates or edits a source
- **THEN** none exists; credential and attachment changes are REST-only admin operations

### Requirement: Existing external mounts remain compatible

An existing `[modules.files.external_mounts.<id>]` configuration SHALL remain valid and SHALL be presented as a `local` source without rewriting the user's file.

#### Scenario: Old TOML still boots
- **WHEN** a server starts with `external_mounts.media.path = "/mnt/media"`
- **THEN** startup succeeds, a `local` source `media` is listed, and Files attaches it as before

#### Scenario: Migration is one-way and idempotent
- **WHEN** the admin later converts the mount to an explicit source
- **THEN** the config key is removed only by the admin, and a restart does not duplicate the source
