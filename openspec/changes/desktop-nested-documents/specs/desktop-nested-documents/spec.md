## ADDED Requirements

### Requirement: Receive documents under managed folders

The Linux command SHALL require opt-in before including new and nested items, check each folder's authorization and report excluded or missing entries.

#### Scenario: Another device creates a nested document

- **WHEN** a member opts in and another device saves a new document in a subfolder
- **THEN** the verified document appears in the same relative location locally

#### Scenario: Access withdrawn

- **WHEN** a folder listing returns HTTP 404 with RFC 9457 type `urn:stube:problem:not-found` or HTTP 403 with type `urn:stube:problem:forbidden`
- **THEN** transfers stop without disclosing hidden contents or removing local drafts

#### Scenario: Rename or deletion

- **WHEN** a known name disappears or identifies another item on either side
- **THEN** the command shows the affected path and pauses discovery without deleting or publishing a replacement

### Requirement: Publish new local documents

The command SHALL publish safe new regular documents and folders after reconnection with create-only requests and preserve conflicts.

#### Scenario: Independent additions

- **WHEN** two laptops create different documents in nested folders while offline and reconnect
- **THEN** both laptops have both documents after reconciliation

#### Scenario: Lost creation reply

- **WHEN** a create is retried after a lost response
- **THEN** the original inputs and Idempotency-Key are reused and only one item is created

#### Scenario: Conflicting names

- **WHEN** the same relative name is used independently with different bytes, including HTTP 409 with type `urn:stube:problem:files:name-conflict`
- **THEN** both drafts remain available and no overwrite occurs without comparison and confirmation

#### Scenario: Write denied

- **WHEN** a create returns HTTP 403 with type `urn:stube:problem:forbidden`
- **THEN** the local draft survives and publication stops
