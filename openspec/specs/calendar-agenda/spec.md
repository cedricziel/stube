# calendar-agenda Specification

## Purpose

Household members can find a shared weekly event and move one occurrence from either Stube client.

## Requirements

### Requirement: Discover household events

Calendar SHALL list only the current household's shared event IDs in stable order.

#### Scenario: Equivalent discovery

- **WHEN** a member uses GET /api/calendar/v1/events and calendar_list_events
- **THEN** both return the same global IDs, including series created by CalDAV, and no calendar contents

#### Scenario: Lost access

- **WHEN** a guest or member without calendar:read lists events
- **THEN** both deny access with 403 urn:stube:problem:forbidden and return no IDs

### Requirement: Shared agenda

Web and Hub SHALL display the same shared weekly schedule in device local time and identify the household audience before saving.

#### Scenario: One moved pickup

- **WHEN** a member creates three weekly Berlin pickups starting March 21 2027 at 09:00 and moves March 28 to 11:00
- **THEN** refreshing in New York shows 04:00, 05:00 and 03:00 with no duplicate and no personal appointments
- **AND** retrying a save with the same Idempotency-Key creates no second revision

#### Scenario: Permission lost or revision changed

- **WHEN** access is denied during refresh or save with 403 urn:stube:problem:forbidden
- **THEN** the client clears the agenda and shows the problem
- **AND** a stale write with 412 urn:stube:problem:precondition-failed requires refresh before replacing the newer revision
