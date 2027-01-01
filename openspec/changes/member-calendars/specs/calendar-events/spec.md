# Spec Delta

## Purpose

Calendar keeps the events people really have, shows on which days they happen, and
lets people add, change and delete them on every surface.

## ADDED Requirements

### Requirement: Keep what calendar programs write

Calendar SHALL accept one RFC 5545 event per resource with any repeat rule, left-out
and added days, any number of changed days, alarms, all IANA time zones, zones defined
in the file and unknown properties and components, and SHALL return exactly the bytes
that were stored.

#### Scenario: Ordinary phone events

- **WHEN** a phone saves a one-off event, an all-day event, a yearly birthday, a monthly "last Friday" event and a weekly event with two changed and one left-out day, each with an alarm and an unknown property
- **THEN** each is accepted, and REST, MCP and CalDAV return the same bytes to a member

#### Scenario: A zone that is named and not defined

- **WHEN** a phone saves a weekly event whose `TZID` has no `VTIMEZONE` in the file
- **THEN** the event is accepted
- **AND** when the name is an IANA one, a change of its time or of one day adds the missing definition
- **AND** when nobody knows the name, one day cannot be changed or deleted, and a new time for the whole event needs another zone

#### Scenario: Refused content

- **WHEN** a client saves a resource with two UIDs, no event, a task, or a `METHOD`
- **THEN** CalDAV answers 403 with `valid-calendar-object-resource`, REST and MCP answer 400 `urn:stube:problem:validation`, and what was stored before stays

#### Scenario: No access

- **WHEN** a guest without a private calendar saves an event, a guest's phone saves to the shared calendar, or any caller lacks `calendar:write`
- **THEN** the answer is 403 before the content is read
- **AND** a guest with a private calendar who names the shared one gets 404 `urn:stube:problem:not-found`, as for an unknown calendar

### Requirement: Bounded reading

Calendar SHALL limit the size, nesting and number of parts of an event and the work of
expanding it, and SHALL say when a result is not complete.

#### Scenario: Event that repeats every second

- **WHEN** a member stores an event that repeats every second since 1970 and another member opens the month
- **THEN** the month answers within 3 seconds with all other events, and that event appears once, on its first day in view, with a note that it repeats too often to show

#### Scenario: Many small costs in one event

- **WHEN** one event carries thousands of repeat rules, or a time zone with thousands of parts, that each stay below the limit
- **THEN** their work counts together, the event appears once with a note that it repeats too often to show, and all other events are complete

#### Scenario: Too much for one answer

- **WHEN** a range needs more work than one request may use
- **THEN** both surfaces return the days found with `incomplete` true, and web and Hub say that some events are missing

#### Scenario: Too large

- **WHEN** a client saves an event above 1 MiB, with nesting deeper than 8 or with more than 2,000 changed days
- **THEN** it is refused with 413 or as unreadable, and nothing is stored

### Requirement: Find the days in a time range

`GET /api/calendar/v1/occurrences` and `calendar_list_occurrences` SHALL return each
day on which an event of the caller's calendars happens between `from` and `to`, at
most 400 days apart, in order of start, in pages. Each item SHALL have the event's
ID, calendar, current `etag`, title, place, start, end, whether it is all day, repeats or
was changed, and a `recurrence_id` when it repeats. All-day events and events without a
zone SHALL use the `time_zone` of the request.

#### Scenario: Clock change

- **WHEN** a weekly 09:00 Berlin event crosses March 28, 2027 and is asked for with `time_zone` `America/New_York`
- **THEN** both surfaces return the same instants, 09:00 in Berlin on each day

#### Scenario: A changed day with its own repeat rule

- **WHEN** a daily event with six days has a changed day that carries a repeat rule of its own
- **THEN** the range shows six days, and the stored bytes keep that rule

#### Scenario: A day named by its date alone

- **WHEN** a timed series names a left-out or changed day by a date without a time
- **THEN** the day on that date by the clocks of the series is left out or changed

#### Scenario: Moved into and out of the range

- **WHEN** a changed day moved from February into March, and another from March into April
- **THEN** the range for March contains the first at its new time and not the second

#### Scenario: Other people's events

- **WHEN** the range covers private events of another member
- **THEN** they are not in the answer, and asking for that member's calendar answers 404 `urn:stube:problem:not-found`

#### Scenario: Range too long

- **WHEN** `to` is more than 400 days after `from`, or a zone is unknown
- **THEN** the answer is 400 `urn:stube:problem:validation`

#### Scenario: A phone asks for more than fits

- **WHEN** a client asks with `calendar-multiget` for events with more than 8 MiB of data
- **THEN** each event that fits is in the answer, each other one is named with 507, and asking again for those returns them

#### Scenario: A phone asks for a time range

- **WHEN** a client sends a `calendar-query` with a `time-range` for events
- **THEN** it gets the events with a day in that range and those that could not be checked, and an unsupported filter answers 403 with `supported-filter`

### Requirement: Create an event from fields

`POST /api/calendar/v1/events` and `calendar_create_event` SHALL create an event from a
title, start and end, repeat, place and notes in the calendar that the request names.

#### Scenario: Same event on both surfaces

- **WHEN** a member creates an event through REST and another through MCP with the same fields
- **THEN** both hold the same event properties apart from UID and time stamp, and an independent program reads the same days from them

#### Scenario: No calendar named

- **WHEN** a request that creates an event, also through `PUT` or `calendar_put_event`, names no calendar
- **THEN** the answer is 400 `urn:stube:problem:validation` and nothing is stored

#### Scenario: Retried creation

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and one event exists
- **AND** a caller who has lost access in between gets 403 or 404 instead of the stored answer

#### Scenario: Foreign calendar

- **WHEN** the request names another member's private calendar
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing is stored

### Requirement: Change or delete one day or the whole series

`PATCH` and `DELETE /api/calendar/v1/events/{id}` with `If-Match`, and
`calendar_update_event` and `calendar_delete_event`, SHALL act on one day when
`recurrence_id` is given and on the whole series otherwise. Every property that the
change does not name SHALL keep its bytes, apart from `DTSTAMP`, `LAST-MODIFIED` and
`SEQUENCE`, which tell calendar programs that the event is newer.

#### Scenario: Read the fields

- **WHEN** a member reads an event through `GET /events/{id}` or `calendar_get_event`, with or without `recurrence_id`
- **THEN** both return the same fields that `PATCH` takes, its reminders and whether it has one, and the stored text
- **AND** a repeat that the fields cannot say is `custom`, and an event whose fields cannot be read has none

#### Scenario: Move one day

- **WHEN** a member moves one day of a weekly event
- **THEN** only that day changes on web, in Hub and on the phone, and the alarm and unknown properties of the series have the same bytes

#### Scenario: Delete one day

- **WHEN** a member deletes one day, also one that was moved before
- **THEN** that day is gone everywhere and the other days stay
- **AND** when it was the last day, the event is deleted, also when its rule ends after a number of times

#### Scenario: Delete the series

- **WHEN** a member deletes the event without `recurrence_id`, or a phone sends `DELETE` with the current ETag
- **THEN** no day of it remains, and its ID answers 404

#### Scenario: Question before an assistant's change

- **WHEN** a person is asked to approve `calendar_update_event`, `calendar_delete_event` or a `calendar_put_event` that replaces an event
- **THEN** the question first says how much is meant, either "Only" and the date of one day or "The whole series" and its first date, then which calendar the event is in, and then the title; an event that happens once shows its date, calendar and title
- **AND** an app that may not read the calendar, and one that names no event, get the same question with only the ID and "Only one day" or "The whole event", so it does not tell whether the event exists

#### Scenario: Question before an assistant saves a new event

- **WHEN** a person is asked to approve a `calendar_put_event` that creates an event
- **THEN** the question first names the calendar and who sees it, as "Private, seen only by you" or "Household, seen by all but guests", then the date, and the title last
- **AND** text that cannot be read leaves "A new event" after the calendar
- **AND** a calendar that the caller cannot change, an unknown one and none all show as "Unknown calendar"
- **AND** `calendar_create_event` runs without a question, unless it sets a reminder that rings for others, and its answer names the calendar

#### Scenario: Deletion without access or revision

- **WHEN** a guest, a caller without `calendar:write` or a member of another household deletes an event, or a REST or MCP request names no revision
- **THEN** REST and MCP answer 403 `urn:stube:problem:forbidden`, 404 `urn:stube:problem:not-found` or 400 `urn:stube:problem:validation`, CalDAV answers 403 or 404, and the event stays
- **AND** a CalDAV `PUT` or `DELETE` without a condition changes or deletes what is there, or creates or answers 404 where nothing is, while a wildcard, repeated or unreadable condition answers 428, as defined in [`contacts-without-condition`](../../../dav-writes-without-condition/specs/contacts-without-condition/spec.md)

#### Scenario: Deletion by a caller who may not read

- **WHEN** a caller with `calendar:write` and without `calendar:read` deletes an event or one of its days
- **THEN** REST, MCP and CalDAV delete it when `If-Match` names the current revision
- **AND** they answer 412 when the event is missing, its revision is another one or it has no such day, so the answer does not tell which
- **AND** a change by such a caller answers 403, also when it repeats the `Idempotency-Key` of a change made with more access

#### Scenario: Changed days would be lost

- **WHEN** a member changes the start or repeat of a series with changed, left-out or added days
- **THEN** the answer is 409 `urn:stube:problem:calendar:changed-days` with their number, and repeating it with `discard_changed_days` true makes the change
- **AND** a new title, place, note or end keeps those days without asking

#### Scenario: Another end of the repeat

- **WHEN** a member changes only when a series stops, by a date, a number of times or not at all
- **THEN** every changed day that the series still has by its original date stays byte for byte, and left-out days stay left out
- **AND** the answer is 409 with the number of changed days after the new end, if there are any, and those alone go with `discard_changed_days` true
- **AND** an end that leaves no day at all is refused with 400 `urn:stube:problem:validation`

#### Scenario: A rule that belongs to its date

- **WHEN** a member moves an event with a `custom` repeat to another date without choosing a new repeat
- **THEN** the answer is 400 `urn:stube:problem:validation` at `/repeat`, and the event stays
- **AND** a new time or time zone on the same date keeps every date of the event, the last one included
- **AND** an `UNTIL` that is a date beside a start with a time counts as midnight of that date, in the list of days and in an edit
- **AND** when the rule itself names times of the day, or repeats more often than daily, a new time gets the same 400

#### Scenario: A last date after the weekday moved

- **WHEN** a weekly event ends on a Tuesday by its `until`, and a member moves it from Tuesdays to Thursdays without naming a repeat
- **THEN** `until` stays the date that the member sees in the form, so the event no longer happens in the week of that Tuesday

#### Scenario: A change that names no time

- **WHEN** a member changes only the title, place or note of an event or of one of its days, also in the night when the clocks change
- **THEN** every day starts and ends at the same instants as before, in every time zone

#### Scenario: Days as other programs name them

- **WHEN** a stored event names a changed day by its date alone, without a time zone, or twice
- **THEN** the day is listed once, in every time zone, and a change or deletion reaches the day that is listed
- **AND** the same holds for a day whose time a clock skips in spring, also when only the event defines its time zone or it has none

#### Scenario: One day that stands for all later ones

- **WHEN** another program changed "this and all later days", and a member changes or deletes that first day alone
- **THEN** the answer is 400 `urn:stube:problem:validation`, and later days can still be changed one by one

#### Scenario: Someone was faster

- **WHEN** `If-Match` names an older revision
- **THEN** the answer is 412 `urn:stube:problem:precondition-failed` and the newer event stays

#### Scenario: Retried change

- **WHEN** a change or deletion is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and the event has changed once

#### Scenario: Denied change

- **WHEN** another member names a private event, or a former member uses an old session
- **THEN** the answer is 404 `urn:stube:problem:not-found` or 401, and the event stays

### Requirement: Change or delete a series from one day on

`PATCH`, `DELETE` and `GET /api/calendar/v1/events/{id}`, `calendar_update_event`,
`calendar_delete_event` and `calendar_get_event` SHALL act on one day and all later ones when
`and_following` is true beside `recurrence_id`. The series SHALL end before that day, and a
change SHALL make an event of its own that has that day and all later ones, in one step.

#### Scenario: A weekly class moves

- **WHEN** a member changes the time of a weekly event from one day in the middle on
- **THEN** every day before it stays as it was, every day from it on has the new time, and no day is missing or there twice, on web, in Hub and on the phone
- **AND** the answer names both events, and the new one is in the same calendar with the same reminders

#### Scenario: Every kind of repeat

- **WHEN** a series repeats every second week, on the last Friday of the month, on whole days or through a change of the clocks, and is split at a day in its middle
- **THEN** both parts together have exactly the days that it had, before the change is applied

#### Scenario: A number of times

- **WHEN** an event that happens ten times is split after four of them
- **THEN** the first part happens four times and the second six, and left-out days count as they did

#### Scenario: Days that were changed one by one

- **WHEN** the start and the repeat stay the same
- **THEN** each changed, left-out or added day goes to the part that has its original date, byte for byte
- **AND** with another start or repeat, the answer is 409 `urn:stube:problem:calendar:changed-days` with the number of those from the chosen day on, and `discard_changed_days` true makes the change

#### Scenario: The first day

- **WHEN** the chosen day is the first of the series, or every day before it was left out
- **THEN** the event keeps its ID, and nothing else is created

#### Scenario: Delete from a day on

- **WHEN** a member deletes a day and all later ones
- **THEN** the days before it stay, no event is created, and the event is deleted when it has no day left

#### Scenario: A series that cannot be split

- **WHEN** another program changed "this and all later days" of the series, or its rule cannot be read as one that goes on from the chosen day
- **THEN** the answer is 400 `urn:stube:problem:validation`, says that this day or all days can still be changed, and nothing changes

#### Scenario: Two people at once

- **WHEN** two members change the same series from a day on, both from the same revision
- **THEN** one succeeds, the other gets 412 `urn:stube:problem:precondition-failed`, and there is one new event

#### Scenario: Denied

- **WHEN** a guest, somebody who can only see the calendar, a caller without `calendar:write`, or a member who names a private event of somebody else sends such a change or deletion
- **THEN** they get the answer of any other change to that event, and neither event is created or changed

#### Scenario: A caller who may change but not read

- **WHEN** a caller with `calendar:write` and without `calendar:read` deletes a day and all later ones, and the event is missing, has another revision, does not have that day or cannot be split there
- **THEN** the answer is the same 412 `urn:stube:problem:precondition-failed` in every case, and nothing changes
- **AND** a change is answered with 403, because its answer would show the event
- **AND** only a caller who may read gets the 400 for a series that cannot be split and the 409 with the number of changed days

#### Scenario: Question before an assistant does it

- **WHEN** a person is asked to approve such a change or deletion
- **THEN** the question says from which day on, in which calendar and the title, when the caller may read that event
- **AND** without `calendar:read`, for an unknown ID and for a private event of somebody else, it only says "One day and all following ones", the same in every case
- **AND** when the new event has a reminder and others have the calendar, the question always comes, also after the person allowed the assistant to act without asking

### Requirement: Tell whether anything changed

CalDAV and CardDAV SHALL answer `getctag` for each calendar and address book that the caller can
list, with a value that differs whenever a name or an ETag in it differs.

#### Scenario: Nothing changed

- **WHEN** a phone asks twice and nothing was added, changed, removed or moved in between
- **THEN** both values are the same

#### Scenario: Something changed

- **WHEN** an event or contact is added, changed or removed, or moves into or out of the collection
- **THEN** the value of that collection differs, and the values of the others stay

#### Scenario: Two people

- **WHEN** two members ask for the same shared collection
- **THEN** they get different values, so they learn nothing by comparing them

### Requirement: Refresh only what changed

CalDAV SHALL support the RFC 6578 `sync-collection` report for each calendar.

#### Scenario: One change in a large calendar

- **WHEN** a phone has a token and one of 20,000 events changed, one was deleted and one was moved to another calendar
- **THEN** the answer names those three resources only, the last two as removed

#### Scenario: Access changed

- **WHEN** the household's access rules changed after the token was issued
- **THEN** the answer is 403 with `valid-sync-token`, and a new list shows only what the member can read now
