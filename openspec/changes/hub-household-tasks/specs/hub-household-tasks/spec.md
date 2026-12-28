## ADDED Requirements

### Requirement: Finish household tasks in Hub

Hub SHALL let authorized members add and check shopping items, assign and complete weekly chores, and see confirmed results in one native list.

#### Scenario: Confirm an occurrence

- **WHEN** a member buys Milk and completes Bins assigned to Sam for 2026-12-29
- **THEN** the refreshed list shows Milk bought and Sam due 2027-01-05 without opening a browser
- **AND** REST, MCP and web Tasks show the same purchase, assignee and next date for that household

#### Scenario: Uncertain write

- **WHEN** an authorized member retries after a lost response
- **THEN** Hub sends the same body and Idempotency-Key and refreshes the list
- **AND** a 409 urn:stube:problem:conflict refreshes the list before another action

#### Scenario: Access revoked

- **WHEN** a read, write or retry returns 403 urn:stube:problem:forbidden
- **THEN** Hub removes rows, names, drafts and pending actions
- **AND** the same member cannot retrieve the list through REST, MCP or web Tasks

#### Scenario: Refresh fails

- **WHEN** a change or refresh is under way, or a refresh fails without a denial
- **THEN** Hub keeps the last confirmed rows of the selected list and the scroll position
- **AND** after a failure it marks them as possibly out of date and offers Retry
- **AND** a denial, another list or another household never shows those rows
