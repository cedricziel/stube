# One household series on two phones

## Why

Two members re-enter the same weekly pickup. When one moves just next week's
pickup, the other still sees the old time. [#1609](https://github.com/cedricziel/stube/issues/1609)
and the [roadmap](../../../docs/roadmap.md) ask for this to work in their existing
phone calendars while their personal appointments stay private.

## What Changes

- Give the household one explicitly shared calendar. Members opt in by saving
  or importing a series there. Personal calendars stay on their devices until
  [`member-calendars`](../member-calendars/proposal.md) adds a private one for
  each member. That change also replaces the weekly-only event profile.
- Start with one timed weekly series, its time zone and a moved occurrence.
  Preserve the series and exception together as a portable iCalendar file.
- Demonstrate a change on phone A and a refresh on phone B across a daylight
  saving transition. Check both neighbouring occurrences and a private control.
  A file import on each phone alone cannot prove synchronization.

## Capabilities

### New Capabilities

- `household-calendar` delivers shared series through CalDAV and single-series
  iCalendar import and export.

### Modified Capabilities

None.

## Impact

A new Calendar module ships in the default server build and image. Each
household turns it on. It uses SDK identity, authorization, protocol routes
and well-known discovery. No core change. Use RFC 5545, RFC 4791 and RFC 4918.
REST PUT and GET at `/api/calendar/v1/events/{id}` and MCP
`calendar_put_event` and `calendar_get_event` import and export the same resource.
Phone discovery, collection queries, reads and writes live under `/dav/calendar/`.

Exclude calendar-wide migration, invitations, reminders, feeds, scheduling,
custom sharing lists, a Stube calendar UI, vendor adapters, contacts and tasks.
