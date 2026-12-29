# Spec Delta

## Purpose

Each member has a private calendar beside the shared household calendar, and only
its owner can read it.

## ADDED Requirements

### Requirement: One private and one shared calendar

Calendar SHALL give each household one shared calendar, which every member except
guests can read and change, and each member one private calendar, which only that
member can read and change. These two default calendars SHALL always exist, beside any that
members add. Events stored before this change SHALL be in the shared
calendar with the same IDs, names and revisions.

#### Scenario: Both calendars are listed

- **WHEN** a member calls `GET /api/calendar/v1/calendars` or `calendar_list_calendars`
- **THEN** both return the same calendars, exactly one with `kind` `private` and one with `kind` `shared` among them, each with a global ID

#### Scenario: Existing events after the upgrade

- **WHEN** a household with shared events upgrades and a connected phone refreshes `/dav/calendar/household/`
- **THEN** every event has the name and ETag it had before, and none is in a private calendar

#### Scenario: Missing scope

- **WHEN** a caller without `calendar:read` lists calendars on either surface
- **THEN** the answer is 403 `urn:stube:problem:forbidden` with no calendar

### Requirement: Only the owner reads a private calendar

No other account SHALL read, change, count or detect an event of a private calendar
through REST, MCP, CalDAV, search, exports, activity, notifications, events or error
text. This includes household owners and admins and instance admins.

#### Scenario: Another member looks for the event

- **WHEN** member A has a private event and the household owner B uses its ID, its calendar's ID or its UID through REST, MCP or CalDAV
- **THEN** each read, change, deletion, move and import answers as for an ID that never existed, with 404 `urn:stube:problem:not-found` or CalDAV 404
- **AND** B can save an event with the same UID in B's own calendar and in the shared one
- **AND** B gets the same 404 for a `PUT` that would create an event under its ID, and nothing changes

#### Scenario: Lists and time ranges

- **WHEN** B lists calendars, occurrences and events, or refreshes a phone
- **THEN** nothing of A's calendar is returned, and no count, limit or cursor changes with A's events

#### Scenario: Nothing leaves the module

- **WHEN** A creates, changes and deletes a private event
- **THEN** no CloudEvent, activity or notification exists for it, and the server log has no title, place or note
- **AND** household search keeps one document of it, which only A finds, until A deletes the event

#### Scenario: The audit does not show who uses Calendar

- **WHEN** B, a household owner, reads the authorization audit before and after A first opens Calendar, saves a private event and reads it
- **THEN** the audit has no new entry
- **AND** the private calendars of all members who were there when Calendar was first opened have the same creation time

#### Scenario: Household export

- **WHEN** the household owner exports the household
- **THEN** the archive holds the shared events, no private event and a fixed note that private calendars are left out, and the note is the same whether or not any exist

#### Scenario: The product says who can read

- **WHEN** a member reads about the private calendar on web, in Hub or in the guide
- **THEN** the text says that no one else sees it in Stube and that whoever runs the server can reach the stored data

### Requirement: Both calendars on the phone

CalDAV SHALL show a member the collections `household` and `private` with the names
"Household" and "Private", beside any added ones, with one app password.

#### Scenario: A private event from the phone

- **WHEN** a phone saves an event to `/dav/calendar/private/`
- **THEN** the member sees it on web and in Hub, and another member's phone, which uses the same address with its own password, does not

#### Scenario: Password revoked

- **WHEN** the phone uses a revoked app password for either collection
- **THEN** the answer is 401 with no name and no ETag

### Requirement: Move an event between calendars

`POST /api/calendar/v1/events/{id}/move` and `calendar_move_event` SHALL move an event
with its bytes and UID to another calendar that the caller can change. The event
SHALL get a new ID. The tool SHALL ask for confirmation each time.

#### Scenario: Share a private event

- **WHEN** A moves a private event to the shared calendar through either surface with the current `If-Match`
- **THEN** other members see it under a new ID, and the old ID answers 404 for everyone

#### Scenario: Take a shared event back

- **WHEN** A moves a shared event to A's private calendar
- **THEN** other members get 404 for the old and the new ID, and their phones drop it at the next refresh

#### Scenario: Refused moves

- **WHEN** B moves A's private event, or A moves an event into B's private calendar
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

#### Scenario: Same event already there

- **WHEN** the target calendar already holds that UID
- **THEN** the answer is 409 `urn:stube:problem:conflict` and both events stay

#### Scenario: Retried move

- **WHEN** the caller repeats the move with the same `Idempotency-Key`
- **THEN** the first answer is returned and one event exists

### Requirement: Leaving a household

When a membership ends, Calendar SHALL give nobody access to that private calendar,
keep it for 30 days for the same account's return, and then delete it. A deleted
account's private calendar SHALL be deleted when the account is.

#### Scenario: Member is removed

- **WHEN** an admin removes A
- **THEN** A's next request answers 401 or 403, and the admin and the household owner get 404 for A's calendar and events

#### Scenario: Member returns

- **WHEN** A joins again within 30 days
- **THEN** A sees the same private events, and nobody else does
- **AND** this is so when A returns as a guest, and A has one private calendar

#### Scenario: Time is up

- **WHEN** 30 days have passed, or the account is deleted
- **THEN** the calendar and its events are gone, and the shared events that A had added stay
- **AND** when A joins again after that, A gets a new, empty private calendar with another ID

#### Scenario: Member becomes a guest

- **WHEN** A is made a guest
- **THEN** A keeps reading, changing and exporting the private calendar, gets 403 `urn:stube:problem:forbidden` when listing shared events and 404 for a shared event's ID, and A's phone finds only Private
- **AND** a guest who never had a private calendar gets 403 `urn:stube:problem:forbidden`
