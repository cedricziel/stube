# Household apps

## Purpose

Let a household open an existing table directly from its launcher while retaining the table's permissions.

## ADDED Requirements

### Requirement: Publish an existing table

Tables SHALL let the owner publish one named launcher entry with a built-in icon and the table's default grid. REST and MCP SHALL enforce the same decisions and return equivalent results.

#### Scenario: Open the same inventory on both clients
- **WHEN** the owner publishes Home Inventory on web and an editor opens it in Hub and updates a location
- **THEN** the original web grid reflects the change and REST and MCP discover the same app ID without a new grant

#### Scenario: Reject unauthorized management
- **WHEN** a reader or editor attempts publication or removal
- **THEN** both transports return 403 urn:stube:problem:forbidden and leave the launcher unchanged

#### Scenario: Preserve restricted access
- **WHEN** a reader attempts to edit through the published grid
- **THEN** the write fails with 403 urn:stube:problem:forbidden and no row changes

#### Scenario: Lose visibility
- **WHEN** access is revoked, Tables is disabled or a caller in another household guesses the ID
- **THEN** discovery omits the entry, both clients remove it on resync and direct app lookup returns 404 urn:stube:problem:not-found

#### Scenario: Remove and republish
- **WHEN** the owner unpublishes and later republishes the same table
- **THEN** the old link returns 404 urn:stube:problem:not-found and the new ID opens the same records with unchanged grants

#### Scenario: Retry publication or removal
- **WHEN** the owner repeats either successful mutation with the original Idempotency-Key
- **THEN** the same result is returned without creating or removing another entry
