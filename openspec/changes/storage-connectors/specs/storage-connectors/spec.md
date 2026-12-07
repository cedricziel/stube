# Spec Delta

## Purpose

Defines the read-only storage contract that lets Files, Photos and Music read content from local paths, SMB, NFS and WebDAV without knowing which protocol delivered the bytes.

## ADDED Requirements

### Requirement: Read-only provider contract

A storage connector SHALL expose listing, stat, ranged reads, content identity and a change feed to the core, and SHALL NOT expose any write operation for remote sources.

#### Scenario: Remote source refuses a write
- **WHEN** a caller attempts to create, rename or delete a node through an SMB, NFS or WebDAV source
- **THEN** the request fails with problem `urn:stube:problem:storage:read-only` and status 405, and the remote object is unchanged

#### Scenario: Local source may write only managed content
- **WHEN** the source is the local provider and the caller writes through Files
- **THEN** the write is allowed only for managed content, never inside the external tree

#### Scenario: Unattached household is denied
- **WHEN** a member of a household the source is not attached to reads any node of that source
- **THEN** the response is problem `urn:stube:problem:not-found` with status 404

### Requirement: Capability declaration

Every provider SHALL declare which optional features it supports, and the core SHALL degrade a missing feature in a defined way rather than failing the request.

#### Scenario: Provider without ranges
- **WHEN** a WebDAV endpoint does not honour byte ranges and a caller reads a segment
- **THEN** the connector serves the range from its cache or returns the whole object with status 200, and the response declares the behaviour

#### Scenario: Provider without change notification
- **WHEN** an SMB share does not support change notify
- **THEN** the source reports `changes: scan` and the scanner polls at `scan_interval`

#### Scenario: Capability listing
- **WHEN** an admin reads the source status
- **THEN** the response lists `ranges`, `etag`, `changes` and `rename_detection` as booleans or enumerated values

### Requirement: Normalized source paths

The contract SHALL represent paths as validated UTF-8 segments, independent of protocol syntax, and SHALL reject traversal, empty segments and protocol-specific separators.

#### Scenario: Backslash is rejected
- **WHEN** a request addresses `dir\\file.txt` on an SMB source
- **THEN** the connector rejects it with problem `urn:stube:problem:storage:invalid-path` and status 400

#### Scenario: Traversal is rejected
- **WHEN** a path contains `..`, an absolute prefix or a symlink escape
- **THEN** the request is rejected with `urn:stube:problem:storage:invalid-path` and status 400

#### Scenario: Unicode name round-trips
- **WHEN** a file named `Urlaub – Café.jpg` is listed and then read
- **THEN** the same normalized segments are used for both operations

### Requirement: Ranged reads and validators

A connector SHALL serve byte ranges without loading the whole object, and SHALL return the provider's strong validator when one exists.

#### Scenario: Range read succeeds
- **WHEN** a caller requests bytes 1024–2047 of a 10 MiB file
- **THEN** the response is 206 with exactly those bytes and a `Content-Range` header

#### Scenario: Conditional read is not modified
- **WHEN** a caller sends `If-None-Match` with the current ETag
- **THEN** the response is 304 with no body

#### Scenario: Weak or absent validator
- **WHEN** the provider returns only a weak ETag or none
- **THEN** the connector synthesizes one from size and modification time and marks it weak in the response

### Requirement: Error taxonomy

Every connector failure SHALL map to one of `unavailable`, `forbidden`, `not-found` or `io`, with a retryable flag, and SHALL surface as an RFC 9457 problem.

#### Scenario: Share goes offline
- **WHEN** an SMB host stops answering
- **THEN** reads fail with `urn:stube:problem:storage:unavailable` and status 503, marked retryable

#### Scenario: Credentials rejected
- **WHEN** the provider rejects the configured credentials
- **THEN** the source status becomes `forbidden`, the error is `urn:stube:problem:storage:forbidden`, and the problem never echoes the secret

#### Scenario: File vanished between list and read
- **WHEN** a listed file is deleted before it is read
- **THEN** the read fails with `urn:stube:problem:storage:not-found` and status 404

### Requirement: Stable identity across rescans

The connector SHALL derive a `SourceId` that stays stable across rescans and, where the protocol allows it, across renames.

#### Scenario: Rename keeps identity
- **WHEN** a file is renamed on a provider that exposes a file identifier
- **THEN** its `SourceId` is unchanged and the change feed reports a rename, not a delete plus create

#### Scenario: No stable identifier
- **WHEN** the provider exposes no file identifier
- **THEN** identity falls back to path plus size plus modification time, and a rename is reported as delete plus create

#### Scenario: Replacement is a new generation
- **WHEN** a file's content changes in place
- **THEN** its identity is kept but its content generation increases, so derived data is invalidated

### Requirement: Change feed

A connector SHALL provide `changed_since` with a cursor, and SHALL fall back to a full scan where the protocol cannot report changes.

#### Scenario: Change notify available
- **WHEN** a file is added to a watched SMB share
- **THEN** `changed_since` reports it within the provider's notification window

#### Scenario: Scan fallback
- **WHEN** the provider has no notification support and the scan interval elapses
- **THEN** the scanner reports additions, modifications, renames and removals since the previous scan

#### Scenario: Cursor is opaque and scoped
- **WHEN** a cursor from another source or an older generation is supplied
- **THEN** the connector rejects it with `urn:stube:problem:storage:stale-cursor` and status 410

### Requirement: Module consumption is protocol-agnostic

Files, Photos and Music SHALL read every connector through the same content contract and SHALL NOT depend on a protocol-specific type.

#### Scenario: Music reads a track over SMB
- **WHEN** a track is listed from an SMB source and played
- **THEN** the module reads it through the content contract with range requests and never sees an SMB path

#### Scenario: Photos derives a thumbnail over WebDAV
- **WHEN** a photo is indexed from a WebDAV source
- **THEN** the derivation job reads the original through the content contract and stores the derivative in managed blobs

#### Scenario: Protocol name never appears in a module API
- **WHEN** a module serializes an object from a remote source
- **THEN** the payload contains a source-relative path and a source id, never `smb://`, `nfs://` or a DAV href

### Requirement: Offline is a state, not an error page

A source SHALL report `unavailable` while retaining its indexed rows, and SHALL resume from the stored generation when it returns.

#### Scenario: NAS sleeps
- **WHEN** an NFS host becomes unreachable
- **THEN** listings of already-indexed folders remain readable, new reads fail 503, and the source status is `unavailable`

#### Scenario: Recovery
- **WHEN** the host returns
- **THEN** the source status becomes `ready` and the next scan reconciles changes without duplicating rows
