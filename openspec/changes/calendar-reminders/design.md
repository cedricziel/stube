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

Other lines of a new alarm are `ACTION:DISPLAY`, the `DESCRIPTION` that the RFC asks for, and a
`UID` (RFC 9074). The description is the fixed word "Reminder" and not the title, so a new title
never leaves an old one in the alarm.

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

`has_reminder` stays in the answer for older clients. It becomes false when the event has only
`ACTION:NONE`: today such an event says that it has a reminder, although nothing rings.

### 4. Several

The form starts with one field and **Add reminder**, up to five. Two at the same time are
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
reminders of the series change.

When a person switches **All day** on or off, the number stays, and the form shows what it now
means, such as "the day before at 23:50". It is never changed or removed in silence.

### 7. REST and MCP

`reminders` is a field of the event in `GET`, `POST` and `PATCH /api/calendar/v1/events`, and in
`calendar_get_event`, `calendar_create_event` and `calendar_update_event`. One service and one
check serve both, as for the other fields. Whoever can change the event can change its
reminders. The question before an assistant's change of a shared event names a new reminder,
because it makes the devices of other people ring.

`calendar_create_event` runs without a question today, also in Household. It asks when the new
event has a reminder and others have the calendar too, for the same reason. The question names
the calendar and who has it, then the reminder, and the title last. Without a reminder, and in
a calendar that only the caller has, it stays without a question.

Reminders appear in no log, event, audit entry or activity.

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

- Decision 12 "Reminders stay with the phone for now" points here once group 3 is merged.
- The scenario "An event the form cannot say in full" no longer lists every reminder, only one
  that the form cannot show.
- The scenario "Read the fields" also returns the reminders.
- The scenario "Question before an assistant saves a new event" no longer says that
  `calendar_create_event` always runs without a question.
