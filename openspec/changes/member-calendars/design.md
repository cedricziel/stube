# Design

## Context

Calendar stores one iCalendar resource for each row in `m_calendar.events`, exactly
as it was sent. All rows belong to the household. `stube-ical` accepts one weekly
series with a count and one moved day. The web fetches every series and expands it
with `ical.js`. REST lists IDs, reads and replaces. CalDAV has no `DELETE`.

Contacts has the same shape and the same need for a private collection. Decisions
1 to 5 are the shared design for both modules. The change `member-address-books`
refers to them and does not repeat them.

## Goals / Non-Goals

Goals: a person can move their real calendar in, use it daily and take it out
without loss, and private events stay private on every path inside the product.
Non-goals are in the proposal.

## Decisions: private and shared collections

### 1. A collection decides who can read. An item has no access rule of its own

A collection is a calendar here and an address book in Contacts. Each household has
one shared collection, and each member has one private collection. These are the default
ones. Calendars that a member adds have a type of their own, see decision 1 of
[`several-calendars`](../several-calendars/design.md).

```rust
AuthzTypeDef::new("calendar")
    .relation("owner", [S::ACCOUNT])
    .relation("member", [S::HOUSEHOLD_MEMBERS])   // core/household#edit
    .permission("view", ["owner", "member"])
    .permission("edit", ["owner", "member"])
    .visibility("view")
```

A private calendar has one `owner` tuple. The shared one has one `member` tuple. The
type has no `household:manage` term and no share role. So a household owner or admin
has no path to a private calendar, and nobody can share one by accident.

Each request opens a collection first, through one function that checks `view` or
`edit`, and then reads items `WHERE calendar_id = …`. Every surface uses that
function: REST, MCP, CalDAV, import and export. Search asks the engine for the collections
that the caller may view, and the summary of a result opens the collection through that
function (`search-everywhere` D2). Items get no authorization tuples.
Their audience is always that of their collection, so tuples for each item would only
be a second copy that can go wrong.

Alternative: one tuple for each event. Rejected. It adds 20,000 tuples for each
member and a backfill, and answers no question that the collection does not.

### 2. Existing items are the shared collection

`calendar_id IS NULL` means the household's shared calendar, as Tasks does for its
original lists. No row is rewritten and no existing event changes its audience. Search names
the shared calendar by its ID, so a missing audience is an error there and never
"everyone".

When someone joins, and when anyone opens Calendar while a calendar is missing, one
transaction creates the shared calendar and a private one for **every** current member
except guests, with their tuples. `ON CONFLICT DO NOTHING` on the unique keys makes
two first requests safe. A guest who becomes a member gets one then, from
`membership.updated`. Creating only the caller's would tell owners and admins, who
can read the authorization audit, when each person first used Calendar.

Connected phones keep `/dav/calendar/household/` with the same names and ETags. The
private calendar appears beside it as `/dav/calendar/private/` when the phone next
looks for calendars. Some phones look only when the account is added again; the
guide says so. Everyone uses the same two addresses with their own password, so an
address names nobody. An account without a private calendar gets 403 there, as it does for
the shared one. The dialogs for leaving and removing say that the private calendar is
deleted after 30 days.

### 3. Nothing says that a private item exists

- A foreign calendar, a foreign event and an unknown ID get the same
  `404 urn:stube:problem:not-found`.
- Uniqueness of UID and resource name is for each collection. Today's
  household-wide rule would tell one member that another already has that UID.
- An event ID stays unique in the household, because links, paths and tools name an event
  without its calendar. A `PUT` that creates an event under an ID that somebody else's
  private calendar has taken answers the same 404, and changes nothing. An unused ID would
  have been accepted, so this one answer does differ. It is accepted: only the owner ever
  sees the ID, its 74 random bits cannot be guessed, and a moved event gets a new one. With
  IDs for each calendar, someone who knew an ID could instead make the owner's link
  ambiguous.
- Limits and their `507` count one collection.
- `GET /calendars` lists only what the caller can read and reports no other number.
- Calendar emits no CloudEvents and writes no activity or notification. It writes one
  search document for each event, with the calendar as its audience. Search leaves out
  other people's before it ranks, counts or cuts a page (`search-everywhere` D1 and D2). A
  test asserts that a private write leaves this document and nothing else.
- Logs carry IDs, sizes and counts, never titles, places, notes or file contents.
- The authorization audit, which household owners and admins can read, shows that a
  private calendar was created for a member. It is created for everyone at once or on
  joining (decision 2), so neither the row nor its time says whether that person uses
  Calendar. Opening Calendar, saving and reading add no row. Leaving and returning
  add rows only at the moment the membership changes, which the household sees anyway.
  This holds for the default calendars. A calendar that a person adds does leave rows, see
  decision 8 of [`several-calendars`](../several-calendars/design.md).

An app password, a session or an assistant with `calendar:read` acts for its account
and so reads that account's private calendar, as `files:read` does for a Home
folder. The guide says so. Contacts follows the same rule.

What remains outside this promise: whoever runs the server holds the database, the
backups and the keys, and can read everything with tools outside Stube. The
privacy text in the product and the guide says this in one sentence. Encryption with
a key that only the member holds would end server-side time range queries, import
and phone sync for these events, so it is not offered.

### 4. Moving an item makes a new item

Moving an event deletes it from one calendar and creates it in the other in one
transaction, with the same bytes and UID, and a new ID, name and ETag. The old ID
then answers 404 for everyone, including people who had read it while it was shared, and
its search document is deleted in the same transaction.
Each collection reports an ordinary deletion or creation to its own readers, which is
also what CalDAV clients do. No object changes its audience in place, so the ACL
epoch does not have to move. Creating or removing a collection's tuples does move it.

The caller needs `edit` on both. Moving to the shared calendar says "Everyone in
your household except guests will see and can change this". Moving out says "The
others will no longer see it. Copies on their phones go away at the next refresh."
The MCP tool uses `always_confirm`, since an assistant must not publish a private
event on a standing approval. `calendar_import_events` uses it too, on every call: the
host does not inspect arguments, and an import into the shared calendar can include
events marked private. The prompt shows the target calendar, whether private
events are included and whether different ones are replaced. It takes these from the
arguments, so they are there when the preview for the numbers fails, and before the numbers,
because the host cuts a long text. A UID that the target already holds is a `409`.

A move needs `calendar:read` too, because a `409` says what the other calendar holds. The
answer names the new ID, the new ETag and the calendar, and no content. A repeated request
gets the first answer only while the caller still has that calendar, else 404. A move into
the calendar that the event is already in is a `400`. In the prompt, a calendar or an event
that the caller cannot read looks like one that does not exist.

The question before `calendar_put_event` creates an event names the calendar and its
audience first too, because the arguments hold only its ID. `calendar_create_event` cannot
replace anything, so it does not ask. The descriptions of both tools tell the assistant to
use the private calendar unless the person asked to share the event.

On the web and in Hub, a new event has its calendar as a choice beside **Save**, and an
event that is there has **Move to …** in its place, for the whole event only and after other
changes are saved. The month shows both calendars. What a person hides is not kept, and
saving or moving an event shows both again, so that no one loses sight of what they just made.
Group 6 of [`several-calendars`](../several-calendars/design.md) replaces this:
what is hidden is kept, and only the calendar that was saved to is shown again.

### 5. Leaving, guests and deletion

| What happens | Private collection | Shared collection |
| --- | --- | --- |
| Member becomes a guest | The owner keeps full use | No access: 403 for the list, 404 by ID |
| Guest who never had one | None is created | No access |
| Member leaves or is removed | Nobody can read it. Kept 30 days | Stays, with what they added |
| Same account returns within 30 days | It is theirs again | Access again |
| After 30 days, or the account is deleted | Deleted | Stays |
| Household is deleted, or the module's data purged | Deleted | Deleted |

A guest keeps their private data, as they keep a Files Home. For them the shared calendar
answers like an unknown one when a request names it, and CalDAV answers 403 for everything
under its address. The core takes away a former member's access in the transaction that
ends the membership, so access ends at once and does not depend on this module. It keeps
the `owner` tuple aside and restores it in the transaction that lets the same account in
again, in any role. App passwords and tokens from before do not work again.

A subscriber on `dev.stube.core.membership.removed` sets `left_at`, and
`membership.created` clears it. `dev.stube.core.account.deleted` deletes the collection, also
while Calendar is off. A daily job deletes collections whose `left_at` is older than 30 days,
and with them the tuple that the core kept: who joins again after that gets a new, empty
calendar with another ID. The job also makes calendars that are missing and corrects
`left_at` when an event never came. It does not run while Calendar is off, so a calendar can
then stay longer than 30 days, still readable by nobody. Handlers and job look at who
belongs to the household now, so a late or repeated event is harmless.

Nobody finds the events of a calendar in search during the 30 days, and their search
documents are deleted with it.

Added calendars follow decisions 6 and 7 of [`several-calendars`](../several-calendars/design.md):
others keep a shared one, and one that only its owner sees is kept for the same 30 days.

Household owners do not receive the collection. This differs from Files, where the
Home goes to the owners, and is deliberate: here the promise is that only the owner
ever reads it. A former member who needs their data asks to be let in again within
the 30 days, then exports it.

This code is `stube_sdk::collections`, which names no calendar term, so that Contacts uses
the same.

## Decisions: events

### 6. Keep bytes, read a projection

The stored text is always the truth. `calcard-next` reads it to answer questions. It
never writes a stored event. A change made in Stube replaces only the content lines
of the properties it changes and leaves every other line, its folding and its
order as it was. `stube-content-lines` finds those lines. It returns the byte range,
name and parameters of each logical line, unfolds and folds, and does nothing else.
Group 6 adds escaping, with its first use. Contacts already does this for one phone number.

A stored resource holds one UID and only `VEVENT` and `VTIMEZONE` components, plus
unknown components, which are kept. It may consist only of changed days without a
series, which clients write when someone is invited to one day. Refused with
`valid-calendar-object-resource`, as RFC 4791 section 4.1 requires: a second UID,
no event, a `METHOD`, tasks and journals. Also refused: more than 1 MiB, nesting
deeper than 8, more than 20,000 content lines, 2,000 changed days, 5,000 left-out or
added days, a UID above 255 bytes (RFC 7986, section 5.3), control characters, which neither
RFC 5545 nor an XML report allows, an event nested in another component, a start that
cannot be read, or bytes that are not UTF-8 with CRLF line ends. Embedded addresses are never fetched.
People listed as invited are kept and never contacted.

An event marked `CLASS:PRIVATE` is kept as sent. A missing `CLASS`, or a `CLASS` of
`PUBLIC` in any case, is public. Any `CLASS` line whose value is not `PUBLIC` is a
private mark, so repeated `CLASS` lines are not public when any of them is not. In a sound
file a UID is private when any part with that UID is private; a UID keeps its exact value,
so a trailing space makes it a different UID. A file that cannot be read fully, or in
which a private mark cannot be assigned to one event, and that has any mark other than
`PUBLIC`, asks for consent for every event: in the shared calendar every event is left out
unless the person includes private events (decision 10). A file without any mark other
than `PUBLIC` behaves as before. A byte order mark at the start of any line is stripped, so
a joined calendar after one is read.

### 7. Library: `calcard-next`, with a guard in front

`stube-ical` keeps its place as the only crate that knows the library.

| Candidate | Result |
| --- | --- |
| `rrule` 0.14 | Most used. Needs `chrono-tz`, which RUSTSEC-2026-0555 marks unmaintained, so `cargo deny` fails. A rule that repeats every second since 1970 did not finish in 30 s |
| `icalendar` 0.17 | No repeats without `rrule`. 0.18 is a release candidate without them |
| `calcard` 0.3 | Archived by its authors. Needs `chrono-tz` |
| `calcard-next` 4.0 | Its maintained successor. Apache-2.0 or MIT, built on `jiff`, which Stube already uses. Reads iCalendar and vCard. `cargo deny` passes |
| `occur` 0.2, `kernoid-pim` 0.11 | Built on `jiff`, pass `cargo deny`, each has bounded work. Both are weeks old with almost no users |
| Our own | Repeat rules with time zones are known for subtle errors. No reason to own them |

Trial on December 27, 2026: 16 sample calendars (clock changes, last Friday, `UNTIL`
in UTC and as a date, `BYSETPOS`, left-out, added and moved days, floating times, a
time zone defined only in the file) gave the same days as the independent reader the
repository already uses in `docs/calendar`. A file with 5,000 events is parsed in
4 ms. A daily event since 1970 expands in 4 ms.

The same trial showed the gap. The library's limit counts days inside the range
only, so an event that repeats every minute since 2000 took 2.7 s and one every
second since 1970 did not finish. `stube-ical` therefore checks each rule before it
expands it, see decision 8.

It also knows time zones only by name. A file may define a zone under any name, such as
"Customized Time Zone", and the library then reads its times as local time without a
word. `stube-ical` works out the changes of such a zone itself, through the same guard,
and gives the library times it reads right. A zone that cannot be read makes the event
unreadable. "This and all later days" works.

A changed day is one day. A rule or added days that it carries are stored, and not
followed: the library would, and show days that no calendar program shows. Some programs
name a left-out or changed day of a timed series by its date alone. It then stands for
that date by the clocks of the series: a left-out date removes all its times, and a
changed day takes the time of the series.

Each day of a series has the same exact length (RFC 5545, section 3.8.5.3), also in
the night when the clocks change. The independent reader keeps the time on the clock
instead, which gives another end on two of the sample days. The start of an event always
counts as one of its days, also when the rule would not find it. The library leaves it
out, so `stube-ical` adds it.

Risk: one maintainer. The version is pinned exactly and left out of automatic
updates, `cargo deny` lets only `stube-ical` (and later the vCard helper) use it, a panic
inside it counts as an unreadable event, stored bytes do not depend on it, and the sample calendars
are a test that a replacement must pass. `chrono` leaves `stube-ical`.

### 8. Bounded work for each request

- Before expanding, estimate the steps from the start of the series to the end of the
  range. Above 50,000 for one event, summed over all its rules and the parts of the time
  zones it defines, with more than 1,000 parts in one rule, or with more than 2,000
  days in one range, the event is not expanded. That covers a daily event for 136 years.
  The event is still stored, synced and exported, and it is answered once, with its
  real first day and `too_often`. The screen shows it on the first day it has in view,
  with "Repeats too often to show". It is left out of a range after its end.
  When its own time zone alone takes too much work, that first day is read by the clocks
  of the request. So a person can always find such an event and delete it.
- A range is at most 400 days. Parsing and expanding run off the request threads
  and stop between resources, and between the parts of a time zone, after 2 seconds or
  64 MiB of text.
- When a bound is hit, or a range holds more than 20,000 days, the answer carries
  `incomplete: true` with the days found, and
  the screen says so. An event is never missing in silence.
- 20,000 events for each calendar. One import file has at most 32 MiB and 50,000
  events, tasks and other entries. The parts of a time zone or of an event do not count.

`first_start` and `last_end` on each row let the database leave out events outside
the range. `last_end` is null for a series without an end, and for one whose end cannot be
read off its rule without expanding it. Such a row is read in every later range.

Each day carries the event's current revision as `etag`, the name it has in the other
answers. The `calendar` field and filter come with the `calendars` table in group 6;
until then every event is in the shared calendar.

One report carries at most 8 MiB of events. A `calendar-multiget` above that answers 507
for each event that does not fit, and the phone asks for those again. One event always
fits. A `calendar-query` for more data than that is refused as a whole with 507, because
it names no events that a phone could ask for again.

A phone that asks with `time-range` also gets the events that could not be checked, because
they cannot be expanded or because the request ran out of its budget. A phone removes what
an answer leaves out, so an extra event is the safe side.

### 9. Structured create and change

`POST` and `PATCH` take and return the same fields on both surfaces: `calendar`,
`title`, `start`, `end`, `repeat`, `location`, `notes`. `start` and `end` are either
`{"date": "2027-03-21"}` or `{"date_time": "2027-03-21T09:00:00", "time_zone":
"Europe/Berlin"}`. An all-day `end` is the day after the last, as in RFC 5545; the
form shows the last day. `repeat` is null or a frequency, an interval, weekdays and an
end (never, a date or a count). A rule that these fields cannot express is returned
as `custom` and kept when other fields change.

`POST` requires `calendar`. It has no default, so no client publishes an event by
leaving a field out. Titles, notes and places keep the limits of one event, and the
answer names the field that is wrong. `POST` refuses a repeat of `custom` and a time
without a zone: neither says what the server should write. From group 10 on, `PUT /events/{id}` and
`calendar_put_event` need it too when they create. This breaks older callers with a
400 on purpose: the alternative is that they publish. Replacing an event does not
need it, and refuses another calendar than the one the event is in with 400.

`PATCH` and `DELETE` need `If-Match`. CalDAV `PUT` and `DELETE` also work with neither
`If-Match` nor `If-None-Match`: `PUT` creates the event or replaces what is there, `DELETE`
deletes it, and the version before is kept for 30 days. `DELETE` answers 404 for an event that
is already gone, so that a phone which lost the first answer stops trying. A wildcard, repeated
or unreadable `If-Match` answers 428. The rule is defined in
[`contacts-without-condition`](../../dav-writes-without-condition/specs/contacts-without-condition/spec.md).
With `recurrence_id`, the value that
`GET /occurrences` returned for that day, they act on one day: a change writes one
changed `VEVENT`, a deletion adds an `EXDATE` and removes a changed day. Without it
they act on the series. Changing the start or the repeat of a series that has changed,
left-out or added days would leave them pointing at nothing. The server refuses with
`409 urn:stube:problem:calendar:changed-days` and the count, until the request
says `discard_changed_days: true`. Changing only text or the end keeps them. Another end of
the repeat alone keeps every day that the series still has, by its original date, and counts
only changed days after it. Left-out days keep their `EXDATE`, also after the end, so they do
not come back when the end moves again. If a series has more than 2,000 days up to its last
changed one, a new number of times counts all of them as before.

`GET /events/{id}` returns the same fields beside the stored text, for the event or
for one day, so a form needs no iCalendar reader. `PATCH` does not take `calendar`:
moving an event has its own request in group 13. A value that is the same as before
is no change. A one-day weekly event follows its new start; any other rule keeps its
weekdays, and an `UNTIL` is written again when the start has another form.

The server writes `VTIMEZONE` for any IANA zone from the time zone data in `jiff`: a
yearly rule where the zone follows one, and single transitions for 20 years where
it does not. The browser then needs neither the zone table nor `ical.js`. Only exact
IANA names are accepted. Other names, and `UTC` in a definition, would leave programs
guessing; `UTC` is written as `Z`.

### 9a. This and all following days

`PATCH`, `DELETE` and `GET /events/{id}` and the three tools take `and_following: true` beside
`recurrence_id`. The series then ends before that day, and an event of its own, with its own ID
and UID, goes on from there. Both are ordinary events, so every program and every phone reads
them. The one-event form of RFC 5545, `RANGE=THISANDFUTURE`, is not written: few programs show
it, and Stube shows it on its first day only.

- **The end of the old series** is the date before the chosen day. A repeat that ends after a
  number of times is shared out: the days before it, left-out ones included, and the rest.
- **The new event** is a copy with a new UID. It starts on the chosen day at the time of the
  series, also when that day was changed alone, and the change then acts on it as on any
  series. Lines that Stube does not know, reminders and an organizer are copied. The name of an
  alarm is not, because no second alarm may have it. An alarm at one fixed moment goes to only
  one of the two.
- **Changed, left-out and added days** go to the part that has their original date. The new
  event keeps its own as long as its start and repeat stay as they were. Otherwise the answer
  is the 409 `changed-days` of decision 9 with the number of those days alone.
- **One event** remains when no day is left before the chosen one, as on the first day of the
  series, and when the change changes nothing. The list of days marks that day with `first`, so
  that web and Hub do not offer the choice there.
- **Refused with 400:** a series that another program changed from some day on, one with several
  rules, an exception rule or no rule, and a day that is not one of its rule. The answer says
  that this day or all days can still be changed. After each split `stube-ical` compares the days
  of both parts, two years around the day, with those of the series, and refuses when one is
  missing or there twice. So a rule that nobody thought of cannot lose a day. Without
  `calendar:read` a deletion that is refused for any of this gets the 412 of another revision.

A change answers with the event that has the chosen day, and names the old series in `ended`
with its new revision. The `ETag` header is that of the event in the path, so of the old one.
Both are written in one transaction that locks the calendar first, as an import does, so of two
people who change one series at once the second gets 412 and leaves no event behind.

The two parts are not linked. There is no undo, as for every other change: a person deletes the
new event and lets the old one go on, and changed days after the split are then lost. An
assistant always asks first when the new event has a reminder and others have the calendar,
because it is a new event that rings for them. Reminders of changed days that go along count.

### 10. Import in two requests, without a staging area

`POST /calendars/{id}/import?dry_run=true` with the file returns the report and
stores nothing. The same request without `dry_run` does it. The browser holds the
file between the two. No unconfirmed private file rests on the server and nothing
needs cleaning up.

The reader groups events by UID and builds one resource for each: the event lines as
in the file, with the time zones they use. Line ends become CRLF. An event without a
UID gets one derived from its bytes, so importing the file again does not duplicate
it. A `METHOD` line is dropped. An import is one transaction: all or nothing.

The order of work is: check the calendar, take one of two places for reading files, read
the file, parse it off the request threads, then lock the calendar, compare and store.
Someone who may not use the calendar gets their 404 before a byte is read. Access is asked
again for the account once the file is there, because the role in the request is from its start. Without a free
place the answer is 429 with `Retry-After`; there is no queue. A file has two minutes to
arrive, and a silence of 15 seconds ends the request.

The route ignores an `Idempotency-Key`. With one, the gateway would hold the whole file
before the calendar is checked. A repeat is safe without it: an event is known by its UID
and a digest of its text, compared under the lock that also guards the writing. So a
repeated or simultaneous import adds nothing twice, and a repeated replacement writes no
new revision. Its report says that the events are already there. The digest ignores
`DTSTAMP`, folding and `PRODID`, which some programs change with every export.

The report counts events that are new, already there and identical, and already there
but different, and lists what is left out with the line, the title and a reason:
tasks and journals, unreadable events, too large, a second event with the same UID, and
other entries. It names the first 200 for each reason and counts all. Too many events for
the calendar answer 507 with the numbers, also in the preview. Different ones are
kept as they are in Stube unless the person chooses to replace them. When the target
is the shared calendar, events marked private or confidential are left out unless the
person includes them. When the file cannot be read fully or a private mark cannot be
assigned to one event, and it has any mark other than `PUBLIC`, every event is left out
with the reason `may_be_private`, and the report says Stube cannot tell which events in the
file are private.

The MCP tool takes the text of a file up to 1 MiB, with the same two steps. For more
it answers `413` and names the web.

### 11. Taking it out again

- `GET /calendars/{id}/export` returns one `.ics` file with every event, which other
  calendar programs import. Identical time zones appear once. Two different
  definitions under one name that is not an IANA name are kept apart by renaming the
  second. An IANA zone gets one new definition that holds since the first year in which
  an event uses it: the stored ones can begin later than another event, and a program
  that reads only the file would show that event at the wrong time.
- The file is read in steps of 500 events or 8 MiB, each with its own access check, so a
  slow download holds no database connection. An event that is there the whole time is in
  the file. One that is added, changed or moved meanwhile can be missing or be the older
  version. When a step fails, the download ends without the last line, and an import of
  it answers that the end is missing.
- The route has no tool: a file with every event does not fit in an answer, and an
  assistant reads the same events with the list and get tools (`ParityExemption`).
- The account export contains the caller's private calendar as stored, one file for
  each event under `calendar/private/`. Someone who left since they asked gets nothing.
- The household export contains only the shared calendar, as today, and a fixed note
  in `calendar/private.txt` that private calendars are left out and each member exports
  their own. The note
  does not say whether any exist. For added calendars see decision 10 of
  [`several-calendars`](../several-calendars/design.md).

In Hub the file is saved with the system dialog. The page passes the calendar's
global ID to `ctx.objects.save`, and Hub fetches the file. This needs an
`ObjectResolver` for `calendar/calendar` and one more object type in Hub's saver.

### 12. Reminders ring on the phone

Alarms are stored, synced and exported, so a connected phone rings for them. Stube itself
sends nothing. The form and both APIs set them: see
[`calendar-reminders`](../calendar-reminders/design.md). Reminders sent by Stube need a job and
the notification service and only help people without a connected phone.

### 13. Refreshing a large calendar

A full list of 20,000 names and ETags is about 6 MB for each refresh. RFC 6578 lets a
phone ask what changed. The token wraps the state from `ctx.changes()` for the
collection, which carries the ACL epoch, so an old one answers the standard
`valid-sync-token` error and the phone lists again. Deleted names are kept for 30
days, as long as the change log. The module's change filter lets every ID of a
collection through, because the caller has just been checked on that collection.

Before that comes `getctag` (group 16a), a vendor extension from
`http://calendarserver.org/ns/` that many clients read. It costs no migration: it is a hash
over the names and ETags that the caller can list, in the order of the names, with their
account. A phone lists again only when it differs. It is no WebDAV standard, so it stays in
Calendar and Contacts, and the shared DAV code does not know it. `sync-collection` follows
after the trial on real devices (#1829).

## Data

Schema `m_calendar`, one schema-only migration for each group that needs it:

```sql
CREATE TABLE calendars (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    account_id uuid,                -- null: the shared calendar
    left_at timestamptz,
    PRIMARY KEY (household_id, id),
    UNIQUE NULLS NOT DISTINCT (household_id, account_id)
);
ALTER TABLE events
    ADD COLUMN calendar_id uuid,    -- null: the shared calendar
    ADD COLUMN first_start timestamptz,
    ADD COLUMN last_end timestamptz,
    ADD COLUMN indexed boolean NOT NULL DEFAULT false;
-- UNIQUE (household_id, href) and (household_id, uid) become
-- UNIQUE NULLS NOT DISTINCT (household_id, calendar_id, href) and (…, uid).
-- (household_id, calendar_id) references calendars and deletes the events with it.
CREATE TABLE removed_events (household_id uuid, calendar_id uuid, id uuid, href text, removed_at timestamptz, …);
```

Every table has forced row-level security. A row with `indexed = false` is read in
every range query until the daily job fills it. At most 2,000 rows can be in that
state, the old limit for a household.

**Rollback.** Restore the pre-upgrade backup and start the previous binary. Do not
start the previous binary on the new data: it would treat private events as shared.
It refuses to start on a migration it does not know, which prevents this. Export
what was added since the backup first.

**Events.** Emits none. Consumes `dev.stube.core.membership.removed`,
`dev.stube.core.membership.created`, `dev.stube.core.membership.updated` and `dev.stube.core.account.deleted`.

**On disk.** Exports hold RFC 5545 files. Nothing else is written.

**Capabilities.** The manifest adds `events` and `jobs`.

## Problems

| Type | Status | When |
| --- | --- | --- |
| `urn:stube:problem:validation` | 400 | Unreadable event, bad range or fields, missing `If-Match` |
| `urn:stube:problem:forbidden` | 403 | Missing scope, or a guest without a private calendar |
| `urn:stube:problem:not-found` | 404 | Unknown, foreign or moved calendar or event |
| `urn:stube:problem:conflict` | 409 | The calendar already holds this UID |
| `urn:stube:problem:calendar:changed-days` | 409 | The change would lose changed or left-out days |
| `urn:stube:problem:precondition-failed` | 412 | Someone saved a newer version |
| `urn:stube:problem:payload-too-large` | 413 | Event or import file above its limit |
| `urn:stube:problem:rate-limited` | 429 | Two other files are being read |
| `urn:stube:problem:insufficient-storage` | 507 | The calendar holds 20,000 events |

CalDAV answers with its own status codes and XML preconditions.

## Risks / Trade-offs

- Phones differ in what they send. Group 1 collects synthetic samples in the shape of
  common clients. The two-phone check of `household-calendar` stays open until real
  phones pass, and Calendar stays off by default until then.
- A person may put a private matter into the shared calendar. New events start in the
  private calendar, and the form names the audience next to Save.
- Repeat rules read by two programs can differ at the edges. The sample calendars
  compare Stube with an independent reader.
- A series whose later days are changed at once by another client (`RANGE=
  THISANDFUTURE`) is kept, but Stube shows the change on its first day only and marks
  the event as "Changed in another app".
