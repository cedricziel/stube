# Read a collection outside Stube

## Purpose

Records will export a consistent UTF-8 snapshot with stable identifiers and a versioned schema.

## ADDED Requirements

### Requirement: Read a collection outside Stube

Records SHALL export a consistent UTF-8 snapshot with stable identifiers and a versioned schema.

#### Scenario: Read without a server
- **WHEN** a reader exports an inventory and joins schema.json to rows.jsonl by field ID in a standalone JSON reader
- **THEN** the original labels, dates, decimal precision and record revisions are recoverable even after a rename

#### Scenario: Empty inventory
- **WHEN** a reader exports an empty table
- **THEN** the schema is present and the record stream is empty

#### Scenario: Denied access
- **WHEN** a member whose read access was never granted or was revoked starts an export or follows an existing download link
- **THEN** the result is identical to a nonexistent collection ID (404 urn:stube:problem:not-found) and returns no data
