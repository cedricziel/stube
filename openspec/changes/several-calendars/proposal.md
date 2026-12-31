# Several calendars, with colours, sharing and week views

## Why

A person has two calendars in Stube: Private and Household. Someone who arrives with
"Work", "Club" and "Children" has to put them all into one of the two and cannot tell
them apart afterwards. A matter for two people in the household is seen by all of them
or by one. The only view is a month, so nobody can see how a day fills up
([#2453](https://github.com/cedricziel/stube/issues/2453), part of
[#1829](https://github.com/cedricziel/stube/issues/1829)).

**Who benefits:** each member of a household, and first the one who keeps more than one
calendar with another service.

**Smallest useful outcome:** a member adds a calendar "Club" with a colour, puts events
in it on the web, and only they see it (groups 1 and 2). Each later group adds one thing
a person can do.

**Proof:** with synthetic data, a member adds three calendars, imports a file into one,
shares one with a chosen person who can only see it and one with the household, hides
one, sees an overlapping week on web, in Hub and at phone width, and finds the same
calendars with names and colours on the phone. After the sharing ends, the chosen person
gets the answer for an unknown calendar everywhere. A deleted calendar comes back.

## What Changes

- Up to 20 added calendars for each person beside Private and Household, each with a
  name and one of eight colours. Everyone can pick another colour for themselves.
- A list of calendars at the side, grouped by who sees them. What a person hides stays
  hidden, on every device.
- An added calendar is seen by only its owner, by the whole household or by chosen
  people. Each of them either can see or can change it.
- Delete a calendar with its events, and restore it for 30 days.
- Day, work week and week beside the month, with overlapping events next to each other
  and all-day events in a row above the hours. Choosing an empty hour adds an event there.
- Added calendars on the phone with name and colour. "Can see" is read-only there.
- Import, export, moving an event, the event form and both data exports work with
  every calendar.

## Capabilities

### New Capabilities

- `added-calendars`: calendars that a person adds, who sees them, their names and
  colours, deletion, and what happens when the owner leaves.
- `calendar-views`: the list of calendars and the day, work week and week views.

### Modified Capabilities

None in `openspec/specs`. The unarchived change
[`member-calendars`](../member-calendars/proposal.md) is amended in place, see
[Spec amendments](design.md#spec-amendments). It is archived before this one.

## Impact

This is a module change in Calendar. It adds nothing to the SDK or the module contract.
The code for added collections names no calendar term and can move into
`stube_sdk::collections` when Contacts needs it. Until then only one module does.

One core change: the four sharing tools accept a calendar as they accept a file today,
and an audience of the whole household. Two modules need it, Files and Calendar. The
REST routes for shares stay as they are.

| REST | MCP tool |
| --- | --- |
| `GET /api/calendar/v1/calendars` (name, colour, access, `deleted`) | `calendar_list_calendars` |
| `POST /api/calendar/v1/calendars` | `calendar_create_calendar` |
| `PATCH /api/calendar/v1/calendars/{id}` | `calendar_update_calendar` |
| `PATCH /api/calendar/v1/calendars/{id}/display` | `calendar_set_display` |
| `DELETE /api/calendar/v1/calendars/{id}` | `calendar_delete_calendar` |
| `POST /api/calendar/v1/calendars/{id}/restore` | `calendar_restore_calendar` |
| `POST /api/calendar/v1/calendars/{id}/take-over` | `calendar_take_over_calendar` |
| `GET /api/calendar/v1/occurrences` (`shown`) | `calendar_list_occurrences` |
| `GET`, `POST /api/v1/shares` | `core_list_shares`, `core_share` |
| `PATCH`, `DELETE /api/v1/shares/{id}` | `core_update_share`, `core_unshare` |

Web and Hub use the same bundle, at `/calendar/agenda`. Hub's file saver learns one more
object type. Unfinished paths stay listed in #1829.

Standards: RFC 4791 (CalDAV), RFC 4918 (WebDAV), RFC 3744 (privileges), RFC 5545
(iCalendar), RFC 9457 (problems). No standard names the colour of a CalDAV collection.
`calendar-color` in the namespace `http://apple.com/ns/ical/` is what clients read.

## Non-goals

- Address books and task lists. They follow the same principle in changes of their own.
- People outside the household, guests as chosen people and links. Calendar feeds are in
  `calendar-ics-subscriptions`.
- Renaming Private or Household, or changing who sees them.
- An access rule for one event, or a view of someone's free time without details.
- A message to a person when a calendar is shared with them. It appears in their list.
- Giving a calendar to another person while its owner is there.
- Creating, renaming or deleting a calendar from the phone's calendar app.
- Free choice of a colour, a colour for one event, and sorting the list by hand.
- Dragging events, or dragging to choose how long one lasts, and printing.
- Deleting a calendar for good before the 30 days are over.
