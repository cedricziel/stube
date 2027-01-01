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

### Requirement: Tasks stay under a refused sign-in

A 401 while the sign-in has not ended SHALL keep the lists, rows, names, shares, open form, typed input, undo and waiting change. A 403 or an ended sign-in SHALL remove them. Typed input, its open form and a waiting change SHALL survive signing in again while the app runs, for the same account and household only. Nothing is sent until the member asks.

#### Scenario: Sign in again with a waiting change
- **WHEN** a change is refused, and the same member signs in again and chooses Retry
- **THEN** Hub sends it once, with the same body and Idempotency-Key

#### Scenario: Sign in again with typed text
- **WHEN** a member with a typed task, an open edit or a typed list name signs in again
- **THEN** Hub shows it again and sends nothing

#### Scenario: Another account signs in
- **WHEN** a change or typed text is waiting and another account signs in
- **THEN** it is neither shown nor sent
