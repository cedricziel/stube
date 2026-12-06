# Spec Delta: scoped-writes

## Purpose

Lets module jobs and event subscribers, which act for no person, write authorization tuples for their own object types and attach blobs they just stored, so Files, Photos and Music can maintain their objects outside requests.

## ADDED Requirements

### Requirement: Tuple writes from job and event scopes

`Authz::write_scoped` and `Authz::remove_object_scoped` SHALL apply writes from a job or event scope of the transaction's household when every tuple's object type belongs to the calling module, validating subjects as `Authz::write` does. A request scope, another household's scope, or a foreign object type SHALL be refused with nothing written. Audit entries SHALL record `actor_type = 'system'` and the module id.

#### Scenario: Scan job writes a parent tuple

- **WHEN** Files' scan job creates a file row for an external entry and writes its `parent` tuple with `write_scoped`
- **THEN** members who can view the mount folder can view the file, and the audit entry has `actor_type: "system"` and client `module:files`

#### Scenario: Foreign object type

- **WHEN** a Photos job calls `write_scoped` with a tuple on `files/folder:F`
- **THEN** the call fails with `AuthzError::Forbidden` and no tuple is written

#### Scenario: Request scope

- **WHEN** a request handler calls `write_scoped` with the request's scope
- **THEN** the call fails with `AuthzError::Forbidden`; request handlers use `write` with the principal

#### Scenario: Remove an object from a purge job

- **WHEN** Files' purge job calls `remove_object_scoped` for a deleted file
- **THEN** the file's tuples are removed, its share links are revoked and the household's `acl_epoch` increases

#### Scenario: Retried job writes once

- **WHEN** a job that wrote a tuple is retried after its transaction committed
- **THEN** the tuple exists once and no second `tuple.added` audit entry is written

### Requirement: Blob references from job and event scopes

`Blobs::reference_scoped` SHALL attach a blob to an object of the calling module from a job or event scope when given a `PutReceipt` from the same module and household, recording no account, so the household is charged. Other grants SHALL NOT be accepted from such scopes, and a receipt from another module or household SHALL fail with not found.

#### Scenario: Job stores and attaches a derivative

- **WHEN** a Photos job stores a preview with `Blobs::put` and attaches it with `reference_scoped` and the receipt
- **THEN** the reference exists with no account and the household's usage includes the preview

#### Scenario: Receipt of another module

- **WHEN** a Music job passes a receipt that Photos' handle produced
- **THEN** the call fails with `BlobError::NotFound` and nothing is attached
