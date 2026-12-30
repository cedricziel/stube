# Design

## Context

What exists today, read in the code on December 30, 2026:

- A contact has no access rule of its own. Its address book decides: the shared book for all
  members except guests, a private book for each member, and books that a person adds. Only
  the owner sees an added book. Sharing one with chosen people is not built.
- `Books::open` in Contacts is the one way to a contact, for REST, MCP, CardDAV and export. It
  asks the core which books the caller may see, and needs the scope `contacts:read`.
- Contacts emits no event and writes no activity. A test holds that
  (`private_write_leaves_no_event_or_activity_and_one_search_document`), because the
  household could learn from one that a private contact exists.
- `stube-vcard` reads `BDAY` as `YYYY-MM-DD` or `--MM-DD`. It knows the year that phones
  write when there is none.
- `Store::places` in Calendar holds the calendars of the caller. Each write, export, import,
  move and CalDAV request finds its calendar there.
- Modules never call each other. The core already runs code of one module for a request that
  another part of Stube answers, with the access of the caller: `SearchSummaries` for search.

## Goals / Non-Goals

Goals: see birthdays without typing them, never see one of a contact that one cannot see, and
have nothing to keep in step. Non-goals are in the proposal.

## Decisions

### 1. Worked out on read, not stored

| | On read | Stored in Calendar |
| --- | --- | --- |
| Who sees it | Contacts answers with its own check, for the person who asks, at that moment | Calendar keeps name, date and book of every contact and asks for the book on each read. One query that forgets it shows a private contact |
| Private contacts | No copy outside Contacts | A copy in the event log and one in Calendar. Contacts would have to announce private contacts, which it avoids today |
| Moved, corrected, deleted, book shared or not | Right with the next request. Nothing to do | An event for each case, in order, and a repair for those that were missed |
| Calendar or Contacts off for a while | Nothing was missed | A catch-up job, and a rule for what stays when Contacts goes off |
| Someone leaves | The core takes the access to the book away | The same, and the copies must go with the book |
| Cost of a read | One query more, over the contacts with a birthday | One query more |
| New code | One small addition to the SDK | Events, a snapshot, a subscriber, a table, a job, an access check. No addition to the SDK |

**On read.** It needs less code, cannot be out of date, and makes the forbidden case, a copy
of a private contact's birthday in a shared calendar, impossible: there is no copy. The price
is an addition to the SDK. The appendix of `core-foundation` planned the stored way, before
private address books existed. It is amended.

Two other ways were left out. The web page could ask Contacts itself, but then an assistant
and the REST answer would know no birthdays, and one module would use the routes of another.
Contacts could write real events, but those can be edited, moved and shared.

### 2. A module offers dates, another one reads them

An addition to the SDK, contract 1.51:

```rust
/// Something of a module that falls on a day.
#[non_exhaustive]
pub struct DatedObject {
    /// An object of the module that offers it. Its link opens it.
    pub object: GlobalId,
    /// Its current revision.
    pub revision: Uuid,
    pub title: String,
    pub date: Date,
    /// The day it goes back to, when its year is known.
    pub since: Option<Date>,
}

#[non_exhaustive]
pub struct DatedObjects {
    pub items: Vec<DatedObject>,
    /// Some are missing.
    pub incomplete: bool,
}

/// Contributed as `Box<dyn DateSource>`, one for each kind.
pub trait DateSource: Send + Sync {
    /// `contacts/birthday`. The first part is the module.
    fn kind(&self) -> &'static str;
    /// Those in the range that the caller of `scope` may see, at most `limit`, by day. `None`
    /// when the caller has no access to any. The source checks this itself.
    fn dates<'a>(&'a self, ctx: &'a ModuleCtx, scope: &'a TxScope, range: Range<Date>, limit: usize)
        -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>>;
}

/// `ctx.dates()`, with the capability `dates`.
pub trait Dates: Send + Sync {
    fn read<'a>(&'a self, scope: &'a TxScope, kind: &'a str, range: Range<Date>, limit: usize)
        -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>>;
}
```

The host finds the source, asks whether the household has its module on, and runs it in the
context of its own module with the scope of the caller. It answers `None` for an unknown kind
and for a module that is off, so the reader needs to know neither. It refuses a job or an
event, which have no caller, with 403. It drops an object of another module and what is
outside the range or above the limit. Calendar closes its own transaction first, so that one
request never holds two database connections.

The module that owns the objects checks access, as with `SearchSummaries`. The host cannot,
because a contact has no rule of its own.

Additive: a new contribution kind, a new capability and a new accessor. The kind must be
`<module>/<name>` of the contributing module, and two sources of one kind stop the start. It
maps to WIT as the host import `dates` and the guest export `date-source`, with records of
strings and dates as `YYYY-MM-DD`. The host part is one file in the `stube` crate beside
`objects.rs`. The web contract does not change.

### 3. The scope of a token counts for both

Birthdays are data of Contacts. An app that a person allowed to read only the calendar must
not learn names and birthdays from it. So a caller needs `contacts:read` beside
`calendar:read`. Without it the entry is missing in the list and the answer has no birthdays.
This is not an error, because the calendar itself is allowed. The descriptions of the two
tools say so, so that an assistant does not claim that there are none. The web page and Hub
have both scopes.

Contacts checks its scope in `Books::open`, so Calendar has no check of its own to forget.

### 4. What Contacts notes

A migration adds `cards.birthday text`: the day as `stube-vcard` reads it, an empty text for a
card without one, and null for a card that was stored before. Every write that sets `summary`
sets it too. A read fills it for older cards in the caller's books, a few in each transaction
and for at most 2 seconds, as the list does for `summary`. What is left makes the answer
incomplete, and the next request goes on. This changes no `ETag` and no revision, so no phone
loads a card again.

The source takes the cards with a birthday from the caller's books, which leaves out deleted
books and cards that describe a group.

### 5. On which day, and how old

- Each year on the day of the birthday. A birthday is a day without a time zone, so it is the
  same day everywhere.
- **29 February** is on 28 February in a year without that day. It stays in the month, and
  nobody notices it a day too late.
- **With a year**, the first entry is the day of birth. `age` is the number of years since.
  On the day of birth itself it is null.
- **Without a year**, it is there every year and `age` is null. The screens then show no age
  and do not hint that one is missing.
- A corrected date or name counts from the next request, for past years too. There is no
  history.
- A date that the card reader does not accept gives no entry. The contact still shows the
  line as it is.

### 6. How it looks in an answer

**The list of calendars.** One more entry with the new field `birthdays` true, the name
"Birthdays", `can_change` false, and `kind` `private` with `seen_by` `you`, because each person
has their own. The field is missing for every other calendar. Decision 9 says why this is no new
`kind`. Its
`events` is the number of birthdays in the next 12 months. It is there when Contacts is on and
the caller may read contacts, also when there is no birthday yet: an entry that comes and goes
would be hard to understand.

Its ID is `stube:calendar:birthdays:<id>`, from a row that is made when the person first lists
their calendars. The row holds the choice to hide it and the colour, and nothing about
contacts. The first colour is pink.

**The days.** A birthday is an item between the events, with the fields that every item has:

| Field | Value |
| --- | --- |
| `id` | The global ID of the contact, `stube:contacts:card:<id>` |
| `calendar` | The ID of the entry "Birthdays" |
| `etag` | The revision of the contact |
| `title` | The name of the contact |
| `start`, `end`, `all_day` | The day, the day after, true |
| `repeats`, `first`, `changed` | True, true only for the day of birth, false |
| `recurrence_id` | The day |
| `birthday` | `{"age": 40}` or `{"age": null}`. Missing for every event |

The title is the name alone. "Birthday" and the age are words of the screen, in its language.
A list of its own beside `items` was left out: it would need its own pages, and a client that
asks for the entry's days by `calendar` would get none.

`calendar` with the ID of the entry gives only birthdays, and `shown` leaves them out while
the person hides them. The limit of 20,000 days in one answer counts both. When Contacts
fails, the events still come and `incomplete` is true.

**No way to write.** The entry is not one of `Store::places`. Creating, moving, importing,
exporting, renaming and deleting find their calendar there, so they answer 404 for it, as for
an unknown one. The core refuses to share it, because it is no type with an access rule. An event route with the ID of a contact answers
as for an unknown event. Only the list, the days and `display` know the entry.

### 7. Not over CalDAV

Phones that synchronize the contacts often show birthdays from them already. A second
calendar with the same days would show each one twice, and a person could not tell which to
switch off. Someone who wants them on the phone connects Contacts, which the same setup
offers. It would also need a second way to write events, tokens that change with every
contact, and a refusal for each write.

A choice for each person can come later when people ask for it. Nothing here is in its way.

### 8. On web and in Hub

- The list has a group "From Contacts" with "Birthdays". Its menu offers another colour and
  nothing else. The page of the guide says that each person sees the birthdays of their own
  contacts there.
- A birthday is in the row for all-day events in day and week, and in the month and the day
  list like an all-day event. It says "Birthday" in words, and "turns 40" when the age is
  known. The colour is never the only sign: beside it is a cake, where a private event has a
  lock. In month and week there is no room for the word, so a screen reader hears it there.
- Choosing it opens the contact with `ctx.openModule("contacts", "/contact/<id>")`, with the
  global ID of the contact, in a window on the web and as a page in Hub. Going back leads to the
  calendar as it was. The menu of a birthday has only "Open contact".
- Until now Hub refused `ctx.openModule` for everything but the phone setup. It also takes the
  route of one contact, from the app that shows, when the household has Contacts. Every other
  target stays `unavailable`. Contacts asks the server for the contact as the same person, so a
  page learns and opens nothing that this person could not open. While that contact shows, Back
  leads to the app that opened it, whose page was kept.
- If the contact is gone meanwhile, Contacts says so as for any old link. If the app cannot be
  opened, the calendar says it and stays as it is.

**Words.** "Birthdays", "Birthday", "turns 40" and "Open contact" are together in one file of the
page. The page chooses them by the field `birthdays`, never by the `name` in the answer, which
is for assistants and other API clients. They are in English like the rest of the calendar
page, so that no window mixes two languages. Group 8 of `interface-language` translates the
page and these four with it.

### 9. Assistants that are already connected

An assistant keeps the tool list that it read and checks later answers against it.

- **A new field is safe.** The published output schemas allow fields that they do not name
  (`published::output`, #2612). So `birthday` in a day and `birthdays` in a calendar arrive.
- **A new value of `kind` is not.** The published schema lists `shared`, `private` and `added`,
  and nothing opens such a list. One entry with another value would make a connected assistant
  refuse the whole answer of `calendar_list_calendars`. So the entry is `private`, which is
  true: only that person sees it. The new field says what it holds.
- `colour` and `seen_by` keep to their present values for the same reason.

The present checks do not cover this, because they compare an answer with the schema of the
same build. Task 3.1 adds one that compares the new answers with the schemas as they were
published before this change. An assistant that has not read the new descriptions sees one more
private calendar that it cannot change, and all-day entries with a name.

Publishing lists of values in the open for all tools would help later changes, but not an
assistant that is connected today. It is a change of its own.

### 10. Who else reads the calendars and the days

The code was searched for every caller of `/calendars` and `/occurrences`:

| Reader | What it does with the entry |
| --- | --- |
| Calendar page, on web and in Hub | The only one that reads both. See below |
| Hub in Dart | Opens the page, finds events with the core search and saves a calendar by its export route. It reads neither list. Birthdays are not in the search of the calendar |
| Photos app, Apple TV, watch, widgets, the Home page | Do not read the calendar |
| Phone setup | Sets up CalDAV, which does not have the entry |
| Paperwork in Files | Works with dates only and does not read the calendar |
| Generated Dart and Swift clients | Have the types, and nothing uses them. The new fields are optional |

Inside the page, these places offer a calendar to write into: the form for a new event, moving,
importing, the menu of an empty day, and the question whether a person can write at all. All of
them ask for `can_change`, so they leave the entry out. A test names each of them, so that a
later one that asks for `kind` alone is found.

These places take `private` or an event for granted and must look at the new field:

- the menu of a calendar, which offers "Export" for a private one,
- the lock beside a private calendar and its events,
- the order of the list, where the private calendar comes first,
- opening, moving and deleting from a day, which would ask for an event with the ID of a
  contact.

## Data

- `m_contacts.cards.birthday text`, migration `0007`.
- `m_calendar.birthdays`, migration `0010`: `household_id`, `private_id`, `id`, `hidden`,
  `colour`. The key is `(household_id, private_id)`, and `id` is unique in the household. It
  refers to the private calendar of the person with `ON DELETE CASCADE`, so it goes with it.
  Row-level security as for every table.

Both take the next free number when they are merged. They change the schema only.
**Rollback:** restore the pre-upgrade backup and start the previous version, which refuses a
newer schema. Contacts and events are not touched, so newer ones can be exported first.

No CloudEvent is emitted or consumed, and nothing is written to activity, the audit, search or
the log. Errors carry no name and no date.

**Data portability:** nothing new on disk. The birthday stays in the vCard of the contact, in
the exports of Contacts.

## Problems

No new problem type. 404 `urn:stube:problem:not-found` for the entry in a request that needs a
real calendar, for somebody else's entry, and for `display` while Contacts is off. 403 as today
for a caller without `calendar:read`.

## Risks / Trade-offs

- An addition to the SDK for one pair of modules. It has one method on each side, and the
  alternative is a copy of private data.
- A person with the same card in two books sees two entries. Each leads to its card, where the
  person can delete one. Joining them by name could hide the wrong one.
- The first request after the update can miss some birthdays in a large address book. The
  screen says that something is missing, as today.
- A birthday that a person entered as an event before appears twice. The guide says so.
- An open calendar shows a changed contact when it loads again, as with an event that somebody
  else changed.

## Spec amendments

- `core-foundation`, appendix "Module walkthroughs", Contacts: the birthdays are read through
  a `DateSource`, and Contacts emits no events for them.
- `member-calendars`, proposal: birthdays from Contacts leave its non-goals and point here.
- `member-address-books`, proposal: the same for showing birthdays in Calendar.
- `connect-a-phone`, design, "One Hub page": Hub accepts one more target, a contact by its global
  ID, and still refuses all others.
