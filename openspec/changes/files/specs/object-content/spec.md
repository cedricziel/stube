# Spec Delta: object-content

## Purpose

Lets a module read the bytes of another module's object by global ID, through the core and without calling that module, so derived-data modules such as Photos and Music can read files that have no blob (external mounts).

## ADDED Requirements

### Requirement: Content sources are contributed per object type

The SDK SHALL define a `ContentSource` contribution keyed by object type and a `Content` service reached through `ctx.content()`. Startup SHALL fail when two enabled modules contribute a source for the same type, or when a module contributes a source for a type whose prefix is not its own module id. `ctx.content()` SHALL return a capability error unless the calling module declares the `blobs` capability. The addition SHALL be additive and raise `MODULE_CONTRACT_VERSION` to 1.1.0.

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

- **WHEN** the SDK's WIT documents are generated for contract 1.1.0
- **THEN** they contain the `content` interface with `read` and the guest `open-content` function under package version 1.1.0
