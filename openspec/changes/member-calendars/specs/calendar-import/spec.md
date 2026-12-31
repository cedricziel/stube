# Spec Delta

## Purpose

A person can bring a complete calendar into Stube, knows what was left out and why,
and can take everything out again.

## ADDED Requirements

### Requirement: Preview an import

`POST /api/calendar/v1/calendars/{id}/import` with `dry_run` and
`calendar_import_events` with `dry_run` SHALL report, without storing anything, how
many events of an `.ics` file are new, already there or different, and which parts are
left out, each with its line, title and reason. For one reason, a report names the first
200 parts and counts all of them.

#### Scenario: Complete export

- **WHEN** a member previews a file with 5,000 events, 12 tasks, one unreadable event and three events that are already in the calendar
- **THEN** the report counts 5,000 readable events of which three are already there, and lists the 12 tasks and the unreadable event with reasons
- **AND** nothing is stored and no part of the file stays on the server

#### Scenario: Private events into the shared calendar

- **WHEN** the target is the shared calendar and a sound file has events marked private or confidential, including when repeated or changed parts share their UID
- **THEN** every event with that UID is listed as left out with reason `private`, and they are imported only when the person includes them
- **AND** a missing or `PUBLIC` CLASS is public, while any `CLASS` line with another value is a private mark, repeated `CLASS` lines are not public when any of them is not, and a UID with a trailing space is a different UID

#### Scenario: A private mark that cannot be assigned to one event

- **WHEN** the target is the shared calendar, the file cannot be read fully or a private mark cannot be assigned to one event, and the file has any mark other than `PUBLIC`
- **THEN** every event is left out with reason `may_be_private`, the report says `private_unclear` and counts all of them as private, and nothing is stored unless the person includes them
- **AND** the question says Stube cannot tell which events in the file are private
- **AND** a file without any mark other than `PUBLIC` behaves as before

#### Scenario: Foreign calendar

- **WHEN** a member previews into another member's private calendar
- **THEN** the answer is 404 `urn:stube:problem:not-found` before the file is read

#### Scenario: Not a calendar, or too large

- **WHEN** the file is not iCalendar, or is above 32 MiB or 50,000 events and other entries
- **THEN** the answer is 400 `urn:stube:problem:validation` or 413 `urn:stube:problem:payload-too-large`

#### Scenario: Server is busy with other files

- **WHEN** two other files are being read at the moment
- **THEN** the answer is 429 `urn:stube:problem:rate-limited` with `Retry-After`, before the file is read

### Requirement: Import all or nothing

An import SHALL store every event of the report in one step, with all its properties,
changed days and time zones, or nothing. Events already in the calendar SHALL stay as
they are unless the person chooses to replace them.

#### Scenario: Import again

- **WHEN** the same file is imported twice, also when its events have no UID
- **THEN** the second import adds nothing and reports every event as already there

#### Scenario: Connection lost

- **WHEN** the connection drops and the request is repeated with the same `Idempotency-Key`
- **THEN** the request succeeds, each event exists once, and the report shows the events that the first request stored as already there
- **AND** the route ignores the key, because with one the server would hold the whole file before it checks the calendar

#### Scenario: Access ends on the way

- **WHEN** a member becomes a guest or leaves while their file for the household's calendar arrives
- **THEN** the answer, also for the preview, is 404 `urn:stube:problem:not-found` and nothing is stored

#### Scenario: Two imports at once

- **WHEN** two requests import the same file into one calendar at the same time
- **THEN** each event exists once, and only one report counts it as new

#### Scenario: Calendar would be too full

- **WHEN** the import would take the calendar above 20,000 events
- **THEN** the answer, also for the preview, is 507 `urn:stube:problem:insufficient-storage` and nothing is stored

#### Scenario: Through an assistant

- **WHEN** an assistant imports a file of at most 1 MiB and the caller confirms this call
- **THEN** the result is the same as over REST, and a larger file answers 413 and names the web

#### Scenario: Standing approval of an assistant

- **WHEN** an assistant that holds a standing approval for `calendar:write`, attended or not, imports a file with private events into the shared calendar
- **THEN** the call waits for the person's confirmation, which names the target calendar and says whether private events are included
- **AND** without that confirmation nothing is stored

#### Scenario: Question without a preview

- **WHEN** an assistant asks to import and the file cannot be checked first, for example because two other files are being read
- **THEN** the question says so, and still says whether private events are shared, different events are replaced, or it is only a preview

### Requirement: Take a calendar out

`GET /api/calendar/v1/calendars/{id}/export` SHALL return one `.ics` file with every
event of a calendar that the caller can read. An account export SHALL contain the
caller's private events as they are stored.

#### Scenario: Out and in again

- **WHEN** a member saves the file on web or in Hub and imports it into an empty calendar
- **THEN** every event has the same content lines as before, and an independent program reads the same days

#### Scenario: Two zones with one name

- **WHEN** two events define the same non-standard zone name differently
- **THEN** both keep their correct times in the file

#### Scenario: Old events in a known zone

- **WHEN** a stored event defines `America/New_York` only from 2026 on, and another event in the same zone is from 1987
- **THEN** the file defines the zone once and since 1987, so a program without time zone data reads both at the correct time

#### Scenario: Saving is interrupted

- **WHEN** the caller loses access, or the server stops, while the file is being saved
- **THEN** the file ends without `END:VCALENDAR`, and an import of it is refused because its end is missing

#### Scenario: Someone else's calendar

- **WHEN** a household owner asks for a member's private calendar, or a caller lacks `calendar:read`
- **THEN** the answer is 404 `urn:stube:problem:not-found` or 403 `urn:stube:problem:forbidden`
