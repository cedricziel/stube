# Isolate collections by household and module

## Purpose

Records will bind each collection to its creating module and household and enforce collection grants on every call.

## ADDED Requirements

### Requirement: Isolate collections by household and module

Records SHALL bind each collection to its creating module and household and enforce collection grants on every call.

#### Scenario: Create and share
- **WHEN** a member creates two user-managed collections with different idempotency keys
- **THEN** each request yields one distinct private collection owned by that member

#### Scenario: Revoke a grant
- **WHEN** the owner grants editor access to a member and subsequently revokes it
- **THEN** the member can edit only while authorized, the ACL epoch advances on each change and a stale authorized sync cursor requires resync (410 urn:stube:problem:cannot-calculate-changes)

#### Scenario: Hide private collections
- **WHEN** a member who never had an owner, reader or editor grant or has lost all such grants lists collections or supplies a collection ID
- **THEN** discovery omits the collection and every direct operation, including a retry with a previously successful Idempotency-Key, returns the same 404 urn:stube:problem:not-found as a nonexistent ID without metadata, cached results or side effects

#### Scenario: Cross a boundary
- **WHEN** another household or another module supplies a known collection ID
- **THEN** the result is 404 urn:stube:problem:not-found without metadata or side effects

#### Scenario: Denied access
- **WHEN** a reader attempts to grant access or inspect grants
- **THEN** the operation fails with 403 urn:stube:problem:forbidden and releases no protected data or changes

#### Scenario: Retry each mutation
- **WHEN** an authorized caller repeats any successful mutation with the same inputs and Idempotency-Key
- **THEN** the original result is returned without duplicate objects, revision increments or grant changes
