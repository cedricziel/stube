# Household calendar

## Purpose

Two members can keep one shared plan current in their phone calendars without
sharing either person's other appointments. Private calendars are specified in
`member-calendars`.

## ADDED Requirements

### Requirement: Portable series

Calendar SHALL import and export one RFC 5545 event, such as a weekly series, as a single resource,
preserving its time zone and detached exceptions without expanding the series.

#### Scenario: Move only the middle pickup

- **WHEN** a member imports three weekly 09:00 Europe/Berlin pickups on March 21, 28 and April 4, 2027 and moves March 28 to 11:00
- **THEN** an independent America/New_York reader shows 04:00, 05:00 and 03:00 respectively after export, with no fourth occurrence
- **AND** the original 09:00 March 28 RECURRENCE-ID and series UID survive

#### Scenario: Protect other appointments

- **WHEN** a member submits a second UID, an invalid calendar or a task in one resource
- **THEN** REST returns 400 urn:stube:problem:validation and leaves the previous resource intact

#### Scenario: Denied import and export

- **WHEN** a guest or former member tries to read or replace a series of the shared calendar
- **THEN** access is denied before parsing or returning any content, with 403 urn:stube:problem:forbidden, or 404 urn:stube:problem:not-found for a guest who has a private calendar

### Requirement: Consistent access and retries

Calendar SHALL use one authorized service for REST, MCP and CalDAV and prevent
lost updates across phones.

#### Scenario: Equivalent import and export

- **WHEN** a member creates a resource with REST PUT or calendar_put_event and reads it through GET and calendar_get_event
- **THEN** the same principal receives identical iCalendar bytes and revision from both paths
- **AND** retrying the same mutation with the same Idempotency-Key returns its original result without another write

#### Scenario: Concurrent edit

- **WHEN** another device has saved a newer revision and a member submits a stale If-Match
- **THEN** REST returns 412 urn:stube:problem:precondition-failed and DAV returns 412 without replacing the new revision

#### Scenario: Missing scope or foreign resource

- **WHEN** a caller lacks the operation scope on either surface
- **THEN** both deny access with 403 urn:stube:problem:forbidden
- **AND** a scoped member looking up a different household's id sees 404 urn:stube:problem:not-found with no metadata

### Requirement: Phone synchronization

Calendar SHALL let two current members discover the shared collection and
refresh the same series through CalDAV with household-bound app passwords.

#### Scenario: Refresh after one edit

- **WHEN** phone A changes one occurrence with a conditional PUT and repeats it with the original precondition
- **THEN** the second write fails with DAV 412 and phone B's next refresh shows the edit once, with neighbouring dates unchanged
- **AND** a private event on phone A never appears in discovery, reports or phone B

#### Scenario: Access removed

- **WHEN** a member loses access after discovery and reuses a saved href or ETag
- **THEN** discovery of household data, REPORT, GET and PUT all fail with DAV 403 or 401 for a revoked credential, with no content or validator
- **AND** the ACL epoch advances and stale client state requires a fresh authorized listing
