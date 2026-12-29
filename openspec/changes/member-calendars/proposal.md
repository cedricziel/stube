# A calendar for daily life, private and shared

## Why

A person who tries to move their calendar into Stube cannot. The server refuses
one-off, all-day, monthly and yearly events, alarms and any property it does not
know, so ordinary phone events never arrive. The web shows a list and creates
weekly events only. Nothing can be deleted. Every event is visible to the whole
household, so a doctor's appointment has no place here
([#2229](https://github.com/cedricziel/stube/issues/2229), part of
[#1829](https://github.com/cedricziel/stube/issues/1829)).

**Who benefits:** each member of a household, and first the one who wants to stop
using another calendar service.

**Smallest useful outcome:** a phone saves an ordinary appointment to Stube and the
web shows it (group 1). Each later group adds one thing a person can do.

**Proof:** a member imports a complete calendar export, reads why anything was left
out, sees the month on web, in Hub and on a phone, changes one day of a repeating
event, keeps a private event that no other member can find, and takes everything
out again in one file that another calendar program opens.

## What Changes

- Accept, store byte for byte and export the events that common CalDAV clients
  write: one-off, all-day, every RFC 5545 repeat rule, left-out days, any number of
  changed days, alarms, unknown properties and all IANA time zones.
- Ask for a time range and get the days on which events happen.
- Month view with today marked, previous, next and Today, and a list of the chosen
  day. It works at phone width.
- One form to add and change an event: title, all day or start and end with date and
  time pickers, repeat (never by default), place and notes. Change or delete one day
  or the whole series.
- One private calendar for each member beside the shared household one, on web, in
  Hub, on the phone, over REST and MCP. Move an event between them.
- Import a complete `.ics` export with a preview and a report of what is left out.
  Save one calendar as one `.ics` file.

## Capabilities

### New Capabilities

- `member-calendars`: private and shared calendars, who can read them, and what
  happens when someone leaves.
- `calendar-events`: which events are accepted, the time range query, and creating,
  changing and deleting events.
- `calendar-import`: import and export of a complete calendar.

### Modified Capabilities

- `calendar-agenda`: the month view replaces the weekly agenda.

The unarchived change [`household-calendar`](../household-calendar/proposal.md) is
amended in place where it says that private calendars stay outside Stube, that only
weekly events are accepted and that a phone cannot delete.

## Impact

This is a module change in Calendar. It adds no core or SDK surface and does not
change the module contract. A new pure helper crate `stube-content-lines` reads the
line format that iCalendar and vCard share; Contacts uses it in
[`member-address-books`](../member-address-books/proposal.md).

| REST under `/api/calendar/v1` | MCP tool |
| --- | --- |
| `GET /calendars` | `calendar_list_calendars` |
| `GET /occurrences` | `calendar_list_occurrences` |
| `POST /events` | `calendar_create_event` |
| `PATCH /events/{id}` | `calendar_update_event` |
| `DELETE /events/{id}` | `calendar_delete_event` |
| `POST /events/{id}/move` | `calendar_move_event` |
| `POST /calendars/{id}/import` | `calendar_import_events` |
| `GET /calendars/{id}/export` | none, a documented `ParityExemption` for a file download |

`GET /events`, `GET /events/{id}` and `PUT /events/{id}` and their tools stay.
Web and Hub use the same bundle, at `/calendar/agenda`. Household and account
exports change. Unfinished paths stay listed in #1829.

Standards: RFC 5545 (iCalendar), RFC 7986 (its newer properties), RFC 4791
(CalDAV), RFC 6578 (collection sync), RFC 4918 (WebDAV), RFC 9457 (problems).

## Non-goals

Later steps, each needing its own decision:

- Reminders sent by Stube. Alarms are kept and phones ring for them. See
  design decision 12.
- Invitations to people outside the household and replies to them.
- Free/busy lookup and finding a time.
- Subscribing to calendar feeds.
- "This and all following days" as a third choice when changing a series.
- Events in household search and birthdays from Contacts.

More calendars for each member, colours, sharing with chosen people and day and week
views are the change [`several-calendars`](../several-calendars/proposal.md).
Private itself stays private and cannot be shared.

Connecting a phone from inside the app is
[#2230](https://github.com/cedricziel/stube/issues/2230).
