## Purpose

Lets a module preserve a blob reference while copying or transforming its own objects inside a host-authorized job or event transaction, without reading or rewriting the stored content.

## ADDED Requirements

### Requirement: Scoped reference transfer

The blob service SHALL let a module attach an existing blob to a target object by proving that a source object of the same module already references that blob. The source, target, blob, and transaction SHALL belong to the same household. The transaction scope SHALL be a job or event scope minted for that household. A successful transfer SHALL create an idempotent reference charged to the household and SHALL NOT read or write blob content. Invalid scopes, unknown blobs, or missing source references SHALL fail with `BlobError::NotFound`.

#### Scenario: Transfer from an existing source object
- **WHEN** a module transfers a blob referenced by its source object to another object in the same household during a job or event transaction
- **THEN** the target references the blob, the household pays for the reference, and blob content is not read or written

#### Scenario: Source object does not reference the blob
- **WHEN** a module requests a transfer from an object with no reference to the blob
- **THEN** the operation fails with `BlobError::NotFound` and creates no target reference

#### Scenario: Scope is not a job or event in the same household
- **WHEN** a module requests a transfer with a request scope or a job or event scope for another household
- **THEN** the operation fails with `BlobError::NotFound` and creates no target reference

#### Scenario: Owner belongs to another module
- **WHEN** a module requests a transfer using a source or target object owned by another module
- **THEN** the operation fails with `BlobError::ForeignOwner` and creates no target reference

#### Scenario: Transfer is retried
- **WHEN** a module repeats a transfer for the same blob and target object
- **THEN** only one target reference exists and the household is charged once
