# Set a reminder in Calendar

## Why

A person who enters "Dentist, 8:30" in Hub or on the web gets no reminder, because the form
does not offer one. To be reminded they have to open the event again in the calendar app of
their phone. Reminders that a phone added are kept today, but Stube shows only that there is
one, not when it rings
([#2453](https://github.com/cedricziel/stube/issues/2453), part of
[#1829](https://github.com/cedricziel/stube/issues/1829)).

**Who benefits:** a member who adds events in Hub, on the web or through an assistant, and has
the calendar set up on a phone or computer.

**Smallest useful outcome:** a member adds an event in Hub with a reminder 10 minutes before,
and their connected iPhone rings (groups 1 to 4).

**Proof:** with synthetic data, a reminder set in Hub rings on a connected iPhone and Mac. A
reminder that the iPhone set is shown in Hub with its time, and is still byte for byte the same
after a change of the title. A second member with the same shared calendar is reminded too, as
the form said.

## What Changes

- The event form gets **Reminder**: none, at the start, 10 minutes, 1 hour or 1 day before.
  For whole days: on the day at 9:00, 1 day before at 9:00, or 1 week before at 9:00.
- An event can have several. A reminder from another app is shown with its time, and is kept
  as it is until the person changes or removes it.
- The form says where it rings: on phones and computers that have this calendar, for everyone
  who has it. Stube sends no reminder itself.
- A repeating event has one set of reminders for all days. One day can have its own.
- REST and MCP read and write the same reminders.
- An assistant always asks before it sets a reminder that rings for other people, also when the
  person allowed it to delete or overwrite without asking.

## Capabilities

### New Capabilities

- `calendar-reminders`: what a reminder of an event is, who is reminded, and how it is set in
  the form, through REST and through MCP.
- `mcp-call-confirmation`: a tool can require the person's yes for one call because of what that
  call does to other people.

### Modified Capabilities

None in `openspec/specs`. The unarchived changes
[`member-calendars`](../member-calendars/proposal.md) and
[`mcp-host`](../mcp-host/proposal.md) are amended, see
[Spec amendments](design.md#spec-amendments).

## Impact

Calendar and its pure helper `stube-ical`. One addition to the SDK and the MCP host (group 2,
module contract 1.38 or the next free one), which existing modules need not know. No migration,
no job and no new permission. The API document, the Dart client and the TypeScript types are generated again.

## Non-Goals

- Reminders that Stube sends, also for people without a connected device. They need a job and
  the notification service.
- A reminder for only one person in a shared calendar.
- A default reminder for new events, reminders by email, sounds and snoozing.
