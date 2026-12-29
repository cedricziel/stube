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

#### Scenario: Hide an unreadable collection
- **WHEN** a caller with no read grant, including a former reader, tries to publish, open or remove an app for that table
- **THEN** REST and MCP give the same 404 urn:stube:problem:not-found as an unknown ID, discovery omits it and neither client retains its contents after resync

#### Scenario: Missing operation scope
- **WHEN** a caller can see the table but lacks the required token scope
- **THEN** REST returns 403 urn:stube:problem:forbidden and MCP omits the tool from discovery
- **AND** calling an approved tool directly without its operation scope returns HTTP 403 urn:stube:problem:forbidden with a WWW-Authenticate insufficient_scope challenge naming the missing scope, without dispatch

#### Scenario: Validate a publication
- **WHEN** the owner submits a blank name, a trimmed name containing control characters or more than 80 characters, or an unsupported icon
- **THEN** both transports return 400 urn:stube:problem:validation and create nothing

#### Scenario: Race to publish one table
- **WHEN** two valid publications of one table with different retry keys compete
- **THEN** one succeeds and the other returns 409 urn:stube:problem:conflict through either transport

#### Scenario: Manage from Hub
- **WHEN** the owner publishes from Hub and later removes the entry there
- **THEN** both launchers reflect each change on refresh and a non-owner has no management actions in either client

### Requirement: Discover household apps privately

The public client surface SHALL let enabled modules declare dynamic apps without embedding household data in shared metadata. Both launchers SHALL discover entries in the active session only.

#### Scenario: Change households during discovery
- **WHEN** a response arrives after the caller changes households or signs out
- **THEN** neither launcher displays the previous household's entries

#### Scenario: Discovery fails
- **WHEN** an enabled provider fails to refresh its entries
- **THEN** both launchers clear that provider's dynamic entries and keep ordinary module navigation available
