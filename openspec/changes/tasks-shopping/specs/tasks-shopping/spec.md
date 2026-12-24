# Spec Delta

## Purpose

Let two people confirm a purchase from separate phones.

## ADDED Requirements

### Requirement: Shared shopping state

Tasks SHALL let non-guest members of the active household list, add and set the checked state of shopping items with the same authorization and results through REST and MCP.

#### Scenario: Two signed-in phones

- **WHEN** Alex adds Milk on one phone and Sam opens Shopping on another in the same household
- **THEN** Sam sees Milk unchecked and can mark it bought
- **AND** Sam sees it checked after confirmation and Alex sees it checked on refresh or return to the page
- **AND** either can uncheck it and both can read the correction through either interface

#### Scenario: Denied access

- **WHEN** a guest or member without edit permission lists, adds or updates items
- **THEN** access is denied with 403 `urn:stube:problem:forbidden` or the equivalent tool failure and no contents or changes
- **AND** an editor in another household sees only their own rows and receives 404 `urn:stube:problem:not-found` for the first household's item

#### Scenario: Invalid label

- **WHEN** a member adds a label empty after trimming or over 200 characters
- **THEN** both interfaces reject it with 400 `urn:stube:problem:validation` and no row

#### Scenario: Lost response

- **WHEN** an authorized member retries the same add or check request with the same Idempotency-Key
- **THEN** the original result returns without another item, revision or change to a later correction

#### Scenario: Two phones edit the same revision

- **WHEN** a different request sets the state using an obsolete revision
- **THEN** both interfaces report 409 `urn:stube:problem:conflict` and preserve the newer state

### Requirement: Honest phone feedback

The phone page SHALL state who can see entries, show only confirmed changes and distinguish stale state from successful refresh.

#### Scenario: Failed update or loss of access

- **WHEN** an update cannot be confirmed
- **THEN** the page offers retry without claiming success
- **AND** on access denial it clears the list and ignores late replies from the old session

### Requirement: Shared data boundaries

Tasks SHALL preserve core resolution and export authorization and recheck access before replay on REST and MCP.

#### Scenario: Mixed resolution batch

- **WHEN** a caller resolves visible, inaccessible and missing IDs together
- **THEN** only visible objects resolve and both inaccessible and missing IDs appear in `not_found` without details

#### Scenario: Export targets

- **WHEN** an owner requests a household archive
- **THEN** the export job includes the shared data for that household only
- **AND** account archives including guest archives omit it and a non-owner household request returns 403 `urn:stube:problem:forbidden`

#### Scenario: Replay after demotion

- **WHEN** a member becomes a guest and retries a previously successful mutation with the original REST Idempotency-Key or MCP idempotency_key
- **THEN** the request fails with 403 `urn:stube:problem:forbidden` or the equivalent tool failure without replaying data
