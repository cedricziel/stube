# Spec Delta: object-content

## Purpose

Lets a module read the bytes of another module's object by global ID, through the core and without calling that module, so derived-data modules such as Photos and Music can read files that have no blob (external mounts).

## ADDED Requirements

### Requirement: Content sources are contributed per object type

The SDK SHALL define a `ContentSource` contribution keyed by object type and a `Content` service reached through `ctx.content()`. Startup SHALL fail when two enabled modules contribute a source for the same type, or when a module contributes a source for a type whose prefix is not its own module id. `ctx.content()` SHALL return a capability error unless the calling module declares the `blobs` capability. The addition SHALL be additive (a minor contract version once released).

#### Scenario: Duplicate source

- **WHEN** two compiled-in modules both contribute a `ContentSource` for `files/file`
- **THEN** startup fails naming both modules and the type

#### Scenario: Foreign type prefix

- **WHEN** module `photos` contributes a `ContentSource` for `files/file`
- **THEN** startup fails naming `photos` and the type

#### Scenario: Undeclared capability

- **WHEN** a module without the `blobs` capability calls `ctx.content()`
- **THEN** it receives `CapabilityError::NotDeclared` and a warning is logged

### Requirement: Content reads are authorized by the core

`Content::read(scope, object, range)` SHALL return the object's bytes for the range only when the owning module is enabled for the scope's household and either the actor is a principal holding `view` on the object, or the actor is a job or event of a module that declares an `EventSubscriber` matching the object type's events (`dev.stube.<module>.<type>.*`); a job or event actor of any other module SHALL get problem type `urn:stube:problem:forbidden`.

#### Scenario: A queue-only worker reads a managed file

- **WHEN** a worker runs an authorized reader’s queue and opens a live managed `files/file` through the core
- **THEN** the host supplies the Files context and the source streams the requested range from that file’s referenced blob
- **AND** the quoted validator contains `c`, the decimal Files `content_version`, a hyphen, and the first 16 lowercase hex digits of that blob’s BLAKE3 hash

#### Scenario: Photos job reads an external file

- **WHEN** a Photos job, whose module subscribes to `dev.stube.files.file.*`, reads `stube:files:file:F` of its own household where F lives on an external mount
- **THEN** it receives the file's bytes with `meta.size`, `meta.media_type` and a strong `meta.etag`

#### Scenario: Module without a matching subscriber

- **WHEN** a job of a module that subscribes to no `dev.stube.files.file` events reads `stube:files:file:F`
- **THEN** the read fails with problem type `urn:stube:problem:forbidden` (HTTP status 403)

#### Scenario: Principal without view

- **WHEN** a request handler reads `stube:files:file:F` with the scope of a principal that cannot view F
- **THEN** the read fails with problem type `urn:stube:problem:not-found` (HTTP status 404)

#### Scenario: Owning module disabled

- **WHEN** Files is disabled for the household and a Photos job reads `stube:files:file:F`
- **THEN** the read fails with problem type `urn:stube:problem:not-found`

#### Scenario: Range read

- **WHEN** a Music job reads bytes 1000–1999 of a 10 000-byte external file
- **THEN** it receives exactly those 1000 bytes and `range` 1000..2000; a range starting beyond the size fails with problem type `urn:stube:problem:blobs:range-not-satisfiable` (HTTP status 416)

### Requirement: Content reads stay in the household

Unknown types, missing or invisible objects and objects of disabled modules SHALL yield problem type `urn:stube:problem:not-found`, and a read SHALL never cross households.

#### Scenario: Object of another household

- **WHEN** a job of household H1 reads the global ID of a file that exists only in household H2
- **THEN** the read fails with problem type `urn:stube:problem:not-found` and no row of H2 is read

### Requirement: Content sources are WIT-expressible

The `ContentSource` contribution and the `Content` service SHALL map to a WIT `content` host interface and a guest `open-content` export of the same package version as the module contract, with byte streams as `wasi:io/streams.input-stream`.

#### Scenario: WIT document matches the contract version

- **WHEN** the SDK's WIT documents are generated for the contract minor that adds content sources
- **THEN** they contain the `content` interface with `read` and `read-for` and the guest `open-content` function under that package version, and, from group 33 on, the manifest's `content-reads` list

### Requirement: Content reads are declared in the manifest

A module SHALL be able to read another module's content only for object types listed in its `Manifest.content_reads` (for example `["files/file"]`); any other read SHALL fail with problem type `urn:stube:problem:forbidden`. The household modules listing SHALL include each module's `content_reads`, so household admins can see which modules read other modules' content.

#### Scenario: Undeclared read

- **WHEN** a module that subscribes to `dev.stube.files.file.*` but does not list `files/file` in `content_reads` reads a file in a job
- **THEN** the read fails with problem type `urn:stube:problem:forbidden` (HTTP status 403)

#### Scenario: Declaration is visible to admins

- **WHEN** a household admin calls `GET /api/v1/household/modules`
- **THEN** the `photos` item lists `content_reads: ["files/file"]`

### Requirement: Reads on behalf of a related object

`Content::read_for(scope, object, via, range)` SHALL return the object's bytes to a principal scope when `via` is an object of the calling module, the principal holds `view` on `via`, and `via` holds a direct relation to `object`, without `view` on `object`. Missing `view` on `via` or a missing relation SHALL yield `urn:stube:problem:not-found`; a job or event scope SHALL yield `urn:stube:problem:forbidden`. Each read SHALL be logged.

#### Scenario: Album viewer downloads an original

- **WHEN** a member who can view album asset A (with `source` = file F) but not F requests A's original, and Photos calls `read_for(F, via = A)`
- **THEN** the member receives F's bytes

#### Scenario: Via without a relation to the object

- **WHEN** Photos calls `read_for(G, via = A)` for a file G that A does not reference
- **THEN** the read fails with problem type `urn:stube:problem:not-found` (HTTP status 404)

#### Scenario: Principal cannot view the via object

- **WHEN** a member who cannot view asset A triggers `read_for(F, via = A)`
- **THEN** the read fails with problem type `urn:stube:problem:not-found`

#### Scenario: Link visitor of an album

- **WHEN** a link principal whose link grants `view` on an album containing A requests A's original
- **THEN** Photos' `read_for(F, via = A)` returns the bytes, and the visitor still cannot read F through Files' routes

### Requirement: Content versions

`ContentRead.meta.etag` SHALL be a strong validator that changes exactly when the object's content changes, so modules can key derived data on it.

#### Scenario: Rename keeps the etag

- **WHEN** a file is renamed without changing its content
- **THEN** `meta.etag` of a later read equals the previous one
- **AND** for managed files, `meta.modified_at` retains its previous value

#### Scenario: New content changes the etag

- **WHEN** a file's content is replaced
- **THEN** `meta.etag` of a later read differs from the previous one
- **AND** replacing managed file bytes advances `meta.modified_at`

### Requirement: A source learns who reads

The core SHALL tell a content source whether an authorized read is for a caller with an account, for the holder of a share link, or for a job or event. A source that does not ask for it SHALL serve all of them alike. A source that refuses some readers SHALL refuse a reader it does not know.

#### Scenario: Photo of a shared album

- **WHEN** the holder of a share link opens a photo of an album, and Photos reads the original through the photo
- **THEN** the source of the original learns that a share link reads

#### Scenario: Preview job

- **WHEN** a job of Photos reads the same original
- **THEN** the source learns that nobody waits for it

### Requirement: Mounted files through other modules

Files SHALL serve the content of a mounted file to a reader with an account that the core has authorized. It SHALL serve a job or event unless reading in the background is switched off for the mount, and SHALL then answer `urn:stube:problem:files:mount-unavailable`. It SHALL answer `urn:stube:problem:not-found` for a share link and for a reader it does not know. It SHALL not touch the disk for those it refuses.

#### Scenario: Person opens a mounted file in another module

- **WHEN** another module reads a mounted file for a member who can view it
- **THEN** the member gets the bytes that are on the disk now

#### Scenario: Photo of a shared album

- **WHEN** a member who cannot view the file in Files opens the original of a photo through an album shared with them
- **THEN** they get the bytes, and get `urn:stube:problem:not-found` once the album is no longer shared with them

#### Scenario: Job reads while people read

- **WHEN** a job reads from a disk and other jobs ask for the same disk
- **THEN** jobs together hold one of the disk's turns, and a person who opens a file does not wait for them

#### Scenario: Link asks for a mounted file

- **WHEN** another module reads the same file for the holder of a share link
- **THEN** the answer is `urn:stube:problem:not-found`, and nothing on the disk is opened

#### Scenario: Member without access

- **WHEN** another module reads the file for a member who cannot view it, or for a member of another household
- **THEN** the answer is `urn:stube:problem:not-found`

### Requirement: Modules learn whether an object still exists

`Content::presence(scope, objects)` SHALL answer for each object whether it is present, in the trash, gone or unknown. It SHALL answer `gone` only when the owning module says for certain that the object does not exist. It SHALL refuse a principal scope, and a module that does not subscribe to the type's events or does not declare the type, with `urn:stube:problem:forbidden`.

#### Scenario: One file in each state

- **WHEN** a job of Photos asks about a live file, a file below a trashed folder, a file on an offline mount and an ID that Files has no row for
- **THEN** the answers are `present`, `trashed`, `present` and `gone`

#### Scenario: Owner turned off

- **WHEN** a job of Photos asks about a file while the household has Files off
- **THEN** the answer is `unknown`

#### Scenario: Not allowed to ask

- **WHEN** a request of a member, or a job of a module without a subscription to `files/file` events, asks about a file
- **THEN** the call fails with problem type `urn:stube:problem:forbidden`
