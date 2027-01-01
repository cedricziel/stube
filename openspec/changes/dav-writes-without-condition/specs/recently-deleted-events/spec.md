## ADDED Requirements

### Requirement: Keep deleted events for 30 days

The server SHALL keep each deleted event for 30 days, whichever way it was deleted, and each
version that a write without a condition replaced. It SHALL keep nothing of other edits and
of moves.

#### Scenario: Every way to delete

- **WHEN** members delete on web, in Hub, over REST, with an assistant, and over DAV with and without a condition
- **THEN** each event is one row under "Recently deleted"

#### Scenario: Moved

- **WHEN** an event moves to another calendar, on the web or by a phone that deletes it here and adds it there
- **THEN** whoever can see it in the new place does not see it as deleted

#### Scenario: Many deletions

- **WHEN** a limit is reached: 20 earlier versions of one event, or 20,000 rows of one calendar
- **THEN** the write succeeds, the oldest row goes and the newest stays

#### Scenario: Too late

- **WHEN** 30 days are over
- **THEN** the row is not shown, restoring it answers 404 `urn:stube:problem:not-found`, the screen says that it cannot be restored any more, and the daily job removes its text

#### Scenario: Gone with its calendar

- **WHEN** the calendar is removed for good, its owner's account is deleted, the owner left 30 days ago, or the household is deleted
- **THEN** nothing kept of it is left

### Requirement: List what can come back

`GET /api/calendar/v1/calendars/{id}/deletions` and `calendar_list_deletions` SHALL list the rows of
one calendar, the newest first, with name, first day, reason, time and the end of the 30 days, in pages.

#### Scenario: Same on both surfaces

- **WHEN** the same member asks over REST and MCP
- **THEN** both give the same rows

#### Scenario: Added again after it was deleted

- **WHEN** an event is deleted and an older copy of it then arrives in the same calendar, as when Thunderbird submits a change anyway
- **THEN** the deleted version is listed with the reason `replaced`, and restoring it keeps the current version
- **AND** nothing is listed when both say the same

#### Scenario: Denied

- **WHEN** a member asks who can only see the calendar
- **THEN** the answer is 403 `urn:stube:problem:forbidden`
- **AND** for somebody else's private one, an unknown one, a deleted one or one of another household it is 404 `urn:stube:problem:not-found`

#### Scenario: Nowhere else

- **WHEN** someone searches, syncs a device, exports or resolves an old link
- **THEN** nothing kept appears

#### Scenario: Deleted before it was shared

- **WHEN** the owner of an added calendar deletes an event and then lets Ben change the calendar
- **THEN** Ben does not see that row, and restoring it answers 404 `urn:stube:problem:not-found`
- **AND** both see what is deleted from then on

#### Scenario: Access given back or taken over

- **WHEN** Ben's access ends and is given back, Ben leaves the household and returns, or Ben takes over a calendar that they could not see
- **THEN** Ben does not see what was deleted before

### Requirement: Restore without losing the current version

`POST /api/calendar/v1/calendars/{id}/deletions/{deletion}/restore` and
`calendar_restore_event` SHALL bring a row back into its calendar. When the event exists there, its current
version SHALL be kept first. A kept event that cannot be read SHALL be refused with 409
`urn:stube:problem:calendar:unreadable` and its row SHALL stay; clients can tell that apart
from `urn:stube:problem:conflict` while a first request with the same `Idempotency-Key` still
runs.

#### Scenario: Deleted by mistake

- **WHEN** a member restores a deleted event on web, in Hub, over REST or with an assistant
- **THEN** it is on every surface and device again, as it was, and the row is gone

#### Scenario: An earlier version

- **WHEN** a member restores the version that Thunderbird replaced
- **THEN** the screen says that the current version is kept, that version is a row, and the earlier one is live

#### Scenario: An assistant

- **WHEN** an assistant restores, also when the person lets it write without asking
- **THEN** the person is asked each time, with the name and the calendar, and without an answer nothing changes

#### Scenario: No room

- **WHEN** the calendar is full
- **THEN** the answer is 507 `urn:stube:problem:insufficient-storage` and the row stays

#### Scenario: Unreadable kept event

- **WHEN** a member restores a kept event that cannot be read, whether or not an event with
  its UID is in the calendar
- **THEN** the answer is 409 `urn:stube:problem:calendar:unreadable` with a detail that it
  cannot be restored
- **AND** the row stays and nothing else changes

#### Scenario: Repeated request

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and it happened once
- **AND** a caller who has lost access in between is refused instead

#### Scenario: Denied restore

- **WHEN** a caller who can only see the calendar, or cannot see it, restores a known row
- **THEN** the answer is 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`, and nothing changes

### Requirement: A series comes back whole

Restoring a series SHALL bring back its rule, its changed days and its left-out days.

#### Scenario: A replaced series

- **WHEN** a series with one moved day and one left-out day is replaced without a condition and then restored
- **THEN** both days are as before, and reminders ring for days to come and for none that passed

#### Scenario: Only some days deleted

- **WHEN** a member deletes one day, or this and later days
- **THEN** nothing is kept, because the series is still there

#### Scenario: Subscribed calendar

- **WHEN** a subscription removes or changes an event
- **THEN** nothing is kept, and the calendar offers no "Recently deleted"
