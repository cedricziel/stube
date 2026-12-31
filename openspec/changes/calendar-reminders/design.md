# Design

## Decisions

### 1. The reminder is part of the event

A reminder is a `VALARM` in the stored event (RFC 5545, section 3.6.6). Phones and computers
already read these lines through CalDAV and ring by themselves. The web page and Hub do not
ring, and neither does the server. So nothing new runs, and a server that is off still leaves
the reminders that a device has.

### 2. One number says when

A reminder is `minutes_before_start`, a whole number. `0` is the start. An event with a time
allows 0 to 40,320 (four weeks). An event of whole days starts at midnight of its first day, so
9:00 on that day is `-540` and 9:00 the day before is `900`. It allows -1,439 to 40,320.

| Choice in the form | Event with a time | Stored `TRIGGER` |
| --- | --- | --- |
| At the start | 0 | `PT0S` |
| 10 minutes before | 10 | `-PT10M` |
| 1 hour before | 60 | `-PT1H` |
| 1 day before | 1,440 | `-P1D` |

| Choice in the form | Whole days | Stored `TRIGGER` |
| --- | --- | --- |
| On the day at 9:00 | -540 | `PT9H` |
| 1 day before at 9:00 | 900 | `-PT15H` |
| 1 week before at 9:00 | 9,540 | `-PT159H` |

A whole day has no time zone, so 9:00 is by the clock of the device. When the clocks change
that night, a device may ring an hour off. The trial records what Apple's apps do.

Other lines of a new alarm are `ACTION:DISPLAY` and the `DESCRIPTION` that the RFC asks for. It
is the fixed word "Reminder" and not the title, so a new title never leaves an old one in the
alarm. An alarm gets no `UID`: RFC 9074 leaves it optional, and the copy of one day would repeat
the one of the series.

### 3. What another app set is shown and kept

| Alarm in the file | What the form and the API say |
| --- | --- |
| `DISPLAY` or `AUDIO`, relative to the start, in whole minutes within the limits | Its time, such as "25 minutes before" |
| At a fixed time, relative to the end, repeated, by email, or not readable | "Set by another app", with the choice to remove it |
| `ACTION:NONE` | Nothing. It never rings. It stays in the file |

Each has an `id`, its place in the event, as the numbers of a contact do. A change sends the
whole list. An entry with only its `id` keeps its bytes. One with an `id` and another time
changes only its `TRIGGER` line, so a sound stays. An entry that is left out is removed. Without
`reminders` in the request all alarms keep their bytes. The revision guards against a place
that has moved meanwhile.

This covers events that a person, a phone or an import stored. A subscription feed is not
covered: `stube-ical` reads and classifies the original feed first, then takes every `VALARM`
block out of each accepted event before the feed is compared and stored. An alarm without an
end stops at its event or at the next calendar part, so a stranger's file cannot make a
household's phones ring, hide a private mark, or merge or drop an adjacent event, as
[`calendar-ics-subscriptions`](../calendar-ics-subscriptions/design.md) decision 7 says.

`has_reminder` stays in the answer for older clients. It becomes false when the event has only
`ACTION:NONE`: today such an event says that it has a reminder, although nothing rings.

### 4. Several

The form starts with one field, on "No reminder". When it has a time, **Add another reminder**
adds a field, up to five. "No reminder" removes one, so a field never goes away under the
keyboard. Two at the same time are
refused for new ones. More than five from another app are all shown and kept.

### 5. Shared calendars

An alarm belongs to the event, and everyone who has the calendar gets the same event, also a
person who can only see it. So it reminds all of them. The line below the choice says so:

- **Only you have the calendar:** "Rings on your phones and computers that have this calendar.
  Stube itself does not ring."
- **Others have it too:** "Rings on phones and computers that have this calendar, for everyone
  who has it. Stube itself does not ring."

When a private event with a reminder moves to such a calendar, the question of the move adds
that its reminder will ring for them too.

We looked for what Apple's apps do with an alarm in a shared calendar. The documentation that we
found says nothing about it. Reports by users say that such alarms arrive on the other devices,
and that some settings did not stop them; they are years old. The trial therefore checks:

1. Both devices ring, also the one of a person who can only see the calendar.
2. Whether a person can switch this off for one calendar on their device.
3. Whether dismissing it on one device silences the other. RFC 9074 lets an app write
   `ACKNOWLEDGED` into the event, and then other devices of the same calendar may stay silent.

If 3 happens, the form has to say so, and removing `ACKNOWLEDGED` from shared events is a
decision of its own.

An app can add its own default alert to an event without one. Stube cannot prevent that.

### 6. Repeating events and single days

The reminders of the series are for every day. **Only this day** copies them to that day and
changes only the copy. A later change of the series leaves days that were changed one by one as
they are, as it does for the title today. The form says how many such days there are when the
reminders of the series change. It counts them in the event's text, which it reads anyway.

When a person switches **All day** on or off, the number stays, and the form shows what it now
means, such as "the day before at 23:50". It is never changed or removed in silence.

One kind of number does not fit: "on the day at 9:00" is `-540`, and an event with a time would
ring nine hours after its start. Nobody can choose that, so:

- **The form** says "9 hours after the start" and asks for another time, or to remove it, before
  it saves.
- **REST and MCP** refuse the change of kind with 400 at the entry, `/reminders/N`, that needs a
  new time. Without a list in the request, N counts in the list of the event. The request has to give it another time or leave it out of its list. Its
  `id` alone is not enough, and neither is a request without `reminders`.
- **A phone** cannot be asked. Its change is stored as it is. Reading an event with a time
  therefore also names a time up to 1,439 minutes after the start, so that the form and both
  APIs show it with its time and not as set by another app. Setting one stays refused.

### 7. REST and MCP

`reminders` is a field of the event in `GET`, `POST` and `PATCH /api/calendar/v1/events`, and in
`calendar_get_event`, `calendar_create_event` and `calendar_update_event`. One service and one
check serve both, as for the other fields. Whoever can change the event can change its
reminders.

Reminders appear in no log, event, audit entry or activity.

### 8. An assistant always asks before a reminder rings for others

A person can tick "Let it delete or overwrite without asking me" for an assistant. That is no
yes to making the phones of other people ring, so this choice never covers such a reminder
(decided by the owner on 2026-12-29).

**What the host can do today.** It decides per tool, not per call. `Confirm::decide` has two
shortcuts, and both look only at the tool:

1. A tool that is neither destructive, nor exposes data, nor is marked `always_confirm` runs at
   once. `calendar_create_event` is such a tool and can never ask.
2. With the standing choice, a destructive tool runs at once unless it is `always_confirm`.
   `calendar_update_event` and `calendar_put_event` are such tools.

`always_confirm` for the whole tool would ask for every new event, also without a reminder.

**What is added.**

- `ToolSpecBuilder::may_always_confirm(when)` says in fixed words when single calls of a tool
  always ask, such as "when it sets a reminder that rings for other people". The host asks the
  module only about these tools, and the consent page shows the words.
- `Module::call_confirmation(ctx, action, args)` answers `AsTool` or `Always` for one call. The
  default is `AsTool`, so existing modules stay as they are. It reads as the caller and changes
  nothing. A module that cannot tell answers `Always`.

**Order in the host.** A repeat of a stored result does not ask the module or the person, as
today. Otherwise the module is asked before both shortcuts. `Always` then takes the way of
`always_confirm`: the approval has to cover the tool, and the standing choice does not count. In
the path without a gate, which has nobody to ask, `Always` is refused. An app that cannot ask
gets `urn:stube:problem:mcp:confirmation-required`, nothing is stored, and the text does not
send the person to a choice that would not help.

A yes counts only for what its question said. The host seals with the question whether the
module required it. When the module requires one by the time of the yes and did not before, for
example because the calendar was shared meanwhile, the host asks again, and a call that waited
for its answer is refused with 409. Between the last check and the call itself a moment is left.
The host and the module use separate transactions, so a share in exactly that moment is not
seen.

**Why in the core.** It serves a concern of every module: consent for effects on other people.
An assistant acts for one person, and whether a call reaches others depends on its arguments.
Calendar is the only user at first, so the answer has two values and no more.

**What Calendar answers.** `Always` when others have the calendar and the call sets a reminder:

| Tool | Sets a reminder when |
| --- | --- |
| `calendar_create_event` | `reminders` is not empty |
| `calendar_update_event` | an entry is new or gets another time |
| `calendar_put_event` | the series or a single day in the text has an alarm that rings and that the same part of the stored event does not have byte for byte |

"Others have the calendar" is Household, and every other calendar that someone else can see.
When a call names a reminder and the calendar or event is unknown, not visible to the caller or
cannot be read, Calendar answers `Always` too, so the answer does not tell which it is. Removing a reminder and
keeping one need no question of their own. Neither does a change that makes an existing reminder
ring at another time or more often: a new start, a new repeat, or switching between whole days
and a time. These calls ask as the tool does today.

`calendar_move_event` always asks already. When the event has a reminder and others have the new
calendar, its question says so, and Calendar answers `Always` for it. A yes to a question from
before the calendar was shared then does not count. `calendar_import_events` always asks too and stays as it is.

**The question** names the calendar and who has it, then the reminder and that it rings for
them too, and the title last, because a person wrote it.

**What the person reads before.** The label of the choice stays true: it speaks of deleting and
overwriting. The consent page adds the words of the tool, "Stube always asks when it sets a
reminder that rings for other people.", and no longer says of such a tool without exception that
it makes changes without asking. The guide says the same.

## Risks

- A person without a connected device sets a reminder and waits for it. The line below the
  choice says that Stube does not ring, and the guide links to **Connect a phone**.
- A device rings only for what it has refreshed. An event that is entered ten minutes ahead can
  be too late. The guide says so, and the trial records how long a refresh takes.
- The words that Apple's apps show for `PT9H` on a whole day. The trial checks them.

## Rollback

No schema changes. An older server keeps the alarms as text and says again only that there is a
reminder.

## Spec amendments

`member-calendars`:

- Decision 12 "Reminders stay with the phone for now" points here once group 4 is merged.
- The scenario "An event the form cannot say in full" no longer lists every reminder, only one
  that the form cannot show.
- The scenario "Read the fields" also returns the reminders.
- The scenario "Question before an assistant saves a new event" no longer says that
  `calendar_create_event` always runs without a question.

`mcp-host`, with group 2:

- The requirement "Confirmation of destructive tools" also names calls for which the module
  requires a yes, and unattended approval does not exempt them.
- The requirement "Consent says what asks first" also names the tools that ask for some calls.
- Decision D5, the order of checks, starts with the answer of the module.
