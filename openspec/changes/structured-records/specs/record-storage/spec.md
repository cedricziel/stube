# Commit each record mutation once

## Purpose

Records will validate and commit each create, patch or delete with a revision, a sync change and a transactional CloudEvent.

## ADDED Requirements

### Requirement: Commit each record mutation once

Records SHALL validate and commit each create, patch or delete with a revision, a sync change and a transactional CloudEvent.

#### Scenario: Write and retry
- **WHEN** a writer creates, edits and deletes a row and retries each operation with its original Idempotency-Key
- **THEN** each revision produces one change and one corresponding created, updated or deleted event with global IDs and no cell values

#### Scenario: Reject stale edit
- **WHEN** two editors submit different edits against the same revision
- **THEN** only one succeeds and the other gets 412 urn:stube:problem:precondition-failed without another change or event

#### Scenario: Invalid document
- **WHEN** a writer submits an unknown field, invalid date or text for a decimal
- **THEN** 400 urn:stube:problem:validation leaves no write, sync entry or event

#### Scenario: Denied access
- **WHEN** a reader attempts any row write
- **THEN** the operation fails with 403 urn:stube:problem:forbidden and releases no protected data or changes
