# Spec Delta

## Purpose

Keep the next weekly chore and responsible person visible to both members.

## ADDED Requirements

### Requirement: Weekly assignment

Tasks SHALL let household editors create, read and complete weekly chores with identical authorization and results through REST and MCP. Completion SHALL advance exactly one scheduled week.

#### Scenario: Assign and complete across a year boundary

- **WHEN** Alex assigns Bins to Sam for 2026-12-29 and Sam completes that occurrence from another phone
- **THEN** the response and both refreshed phone views show Sam and 2027-01-05
- **AND** reading through either interface returns the same date and account

#### Scenario: Retry and race

- **WHEN** a caller retries creation or completion with the same Idempotency-Key and payload while authorized
- **THEN** the original result returns without another chore or another week
- **AND** a competing completion with a distinct key for the old date fails with 409 `urn:stube:problem:conflict`

#### Scenario: Denied access

- **WHEN** a guest or account lacking household edit lists, creates or completes chores
- **THEN** both interfaces deny access with 403 `urn:stube:problem:forbidden` and disclose or change nothing
- **AND** an editor elsewhere cannot see these chores and receives 404 `urn:stube:problem:not-found` on completion by ID

#### Scenario: Invalid assignment or date

- **WHEN** an editor submits a guest, unknown or outside account, invalid title, impossible date or unrepresentable next date
- **THEN** both interfaces reject the write with 400 `urn:stube:problem:validation` without identifying the account

#### Scenario: Member leaves

- **WHEN** the assignee loses household edit
- **THEN** refreshed views and exports omit the account and show the chore as unassigned
- **AND** completion without explicit takeover returns 409 `urn:stube:problem:conflict` while a current editor can complete and take the next week

### Requirement: Due across lists

Tasks SHALL return, in one read through REST and MCP, the weekly chores due up to a given day in every list that the caller can see, the longest due first, each with the list's ID and name. It SHALL apply the access rules of reading one list, limit the page and say when more are due.

#### Scenario: Lists of all kinds

- **WHEN** chores are due in the household's lists, in the caller's private list and in a list that somebody shared with them
- **THEN** one read returns them all, and none that is due later or was deleted

#### Scenario: Lists the caller cannot see

- **WHEN** a chore is due in a private list of somebody else, in a list not shared with the caller or in another household
- **THEN** the answer leaves it out and says nothing about it

#### Scenario: More than the limit

- **WHEN** more chores are due than the limit allows
- **THEN** the answer has a cursor that leads to the rest

#### Scenario: No valid day

- **WHEN** the day is missing or impossible
- **THEN** both interfaces answer 400 `urn:stube:problem:validation`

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
