# Design

## Context

Decisions 1 to 10 of [`several-calendars`](../several-calendars/design.md) are the base. This
file says only what differs. "List" and "book" stand for "calendar", "task" and "contact" for
"event".

**Contacts** already has what Calendar had: `books` through `stube_sdk::collections`,
`cards.book_id` with null for Household, and both books at `/dav/contacts/`.

**Tasks** is not part of Calendar. It has `lists`, `shopping_items` (a task to tick off) and
`chores` (a weekly task with a person and a date). `list_id` null means the original Shopping
or Chores list. Every check asks for `edit` on the household, and changes find a task by its
ID alone. Hub has native Tasks screens, so each Tasks screen exists twice.

## Decisions: both

### 1. The same words and shapes

| | Calendar | Tasks | Contacts |
| --- | --- | --- | --- |
| Only you | Private | Private | Private |
| The household's | Household | Shopping, Chores and the named lists of today | Household |
| Added type | `calendar/added` | `tasks/added` | `contacts/added` |
| `kind` | `shared`, `private`, `added` | the same | the same |

Headings, questions, dialogs and the sentence about who sees something are Calendar's, with
the noun exchanged: "Only you", "Shared with the household", "Shared with chosen people".
Limits are the same: 20 for each person, deleted ones included, and 30 days.

A name of a new list or book follows Calendar's rule and stands after the fixed text of a
question. "Private" and "Household" are refused, also for a new household list. A list name
keeps its 80 characters of today, a book name has 60 as a calendar has.

### 2. What is shared, and what is not

Three modules would hold the same code. The smallest pieces that end this:

1. **`stube_sdk::collections::Added`**: Calendar's `added.rs` with the type, opening,
   creating, renaming, the limit, deleting, restoring and leaving. The rule for names
   follows with its second user, because its words name what the module holds. It
   decides who reads private data, so a fix must reach all three. It names table and type as
   `Collections` does and knows no colour: Calendar keeps its colour column to itself. It is a
   library over `ctx.authz()` and a transaction. It adds no service, and a component compiles
   it in, so WIT does not change. The module contract gets a new minor version.
2. **The list at the side in `@stube/ui`**: headings, entries, a menu for each and **New**.
   Calendar builds it (group 6 there). The second module that needs it moves it, with a
   variant for one open entry beside the one with ticks.

Routes, tools and dialogs stay in each module. They are short, and their schemas and words
differ.

The move happens after group 3 of `several-calendars`, when delete, restore and leaving are
there. It changes `stube-calendar`, so it is agreed with whoever builds that change, and
Calendar's tests stay as they are. Groups 1 to 4 here do not wait for it.

### 3. Nothing leaves the phone by surprise

A phone has both books today. A contact that moves to an added book must stay on it. So the
CardDAV address of added books is in the same pull request as the route that adds a book, and
the screens come after it. Tasks has no phone connection today. When it gets one, all lists
are in it from the first day.

### 4. Leaving, records and exports

Leaving, becoming a guest, taking over and the authorization audit follow decisions 7 and 8 of
`several-calendars`. The dialogs for leaving a household, removing a member and deleting an
account name private lists too.

An account export holds the private list and the owned added ones, a household export the
household's lists, what the whole household can see, and the fixed note that others are left
out. The rule for a guest who shared is decision 10 there.

Private and added lists write no search document, CloudEvent or activity, and no name to a
log. A task that moves out of a household list leaves search in the same transaction.

## Decisions: Tasks

### 5. One table, three kinds of list

`lists` keeps its rows. New columns say whose a list is:

| Kind | `account_id` | `added` | Who |
| --- | --- | --- | --- |
| `shared` | null | false | Everyone except guests, as today. Type `tasks/list` is not touched |
| `private` | the person | false | Only that person. Type `tasks/private`, made by `Collections` |
| `added` | the owner, or null | true | Decision 1 of `several-calendars` |

`Collections` always makes one shared row. In Tasks the household's part is many lists, which
exist already. `private_only()` leaves that row out. Alternative: a row that stands for "the
household's lists". It would be in every query over lists and mean nothing to a person.

A private or added task always has a `list_id`. A list query that names no list still means
Shopping or Chores and cannot find one.

**Every way to a task goes through its list.** `Store::open` replaces `Shopping::open`. It
returns the lists that the caller can see and those they can change. Each statement that finds
a task by ID also names those lists, so a foreign task is 404. The same holds for undo by
deletion ID, resolvers, search and exports. The test that tries every route and tool with
foreign IDs comes first.

A guest who had a private list keeps it. Without one, every answer stays 403.

### 6. A new list

`POST /lists` takes `kind`: `added`, or `shared` for a list that belongs to the household. The
form offers "Only you" and "Everyone in your household", and starts with "Only you". This is
one step more than Calendar has, because people make household lists in Tasks today and must
not lose that while sharing is not there. The list is empty at that moment, so nothing is
published.

Without `kind` the list is shared, as today. A released Hub app sends none, and its screen
says that everyone sees all lists. The tool requires `kind`, so an assistant has to say it.

Anyone in the household can go on renaming a household list, and can delete it when it is
empty. A private or added list keeps its tasks when it is deleted, and restoring brings them
back.

### 7. Weekly tasks in a list of one's own

The person who does a weekly task must be able to change its list. In a list that only one
person sees that is always this person, so the form leaves the choice out. Anyone else is 400.
When someone loses a list, their tasks there say **Unassigned**, as after leaving today.

### 8. Moving a task

**Move to …** offers every list that the person can change. The task gets a new ID and the old
one is gone, as for events, so nobody can follow it into a private list. A task that is ticked
stays ticked. A weekly task whose person cannot use the new list goes to the one who moves it,
and the question says so.

A question comes first when the audience changes: "Everyone in your household except guests
will see “Present”." or "Only you will see “Present”. It disappears for the others." Between
two household lists there is none. The tools always confirm, because a call does not show the
person which list is meant.

### 9. Many items at once

Enter adds the item and the field stays ready for the next one. Pasting several lines shows
"Add 12 tasks" and adds them in one step. Empty lines and list marks at the start (`-`, `*`,
`•`, `[ ]`) are left out. One request takes 1 to 100 items of 200 characters. All are added or
none, and a problem names the line. A retry with the same key adds nothing twice.

This works in every list, so a shopping list needs no kind of its own.

### 10. Tasks on the phone

`/dav/tasks/` is a second CalDAV address beside `/dav/calendar/`, with its own app password.
Alternative: task lists within the calendar's address. A phone would need one account less,
but Calendar would have to read Tasks, and modules never call each other. The QR setup puts
both accounts on an Apple device in one step. `/.well-known/caldav` stays with Calendar.

The app for Android finds one CalDAV address in each account, and from the server's address
alone that is Calendar. So the page for Android has a second button when Tasks is chosen,
with the address of Tasks in its link. An app is behind that button when its module offers
CalDAV or CardDAV without a claim for `/.well-known/`. The setup names no module.

The phone's app is called Reminders, and the lists keep their names. So the steps for Tasks
have their own words, and they do not speak of Private and Household.

| Address | List |
| --- | --- |
| `/dav/tasks/private/` | Private |
| `/dav/tasks/<uuid>/` | Every other list, household or added, with its name |

- A list that the person cannot use, a deleted one and an unknown one give the same 404. That
  comes before any ETag is looked at, so an old one never gets 304 or 412.
- The ETag of a task is its ID and revision. Every change raises the revision, and a moved
  task has another ID. A task that no phone wrote is `<id>.ics`, made from its fields.
- A phone's text is kept in one table for both kinds of task, so that a list has each file name
  and UID once. A change on the web edits it in the same transaction. Exports hold it as
  `ical`, and it goes with its task: after 30 days when the task was deleted or its owner left.
- PUT and DELETE name the version that the phone read. Without one the answer is 428, with an
  old one 412. The web gets 409 when the phone was faster, so nothing is lost silently. Only
  when the phone turns a weekly task into one to tick off, or back, the web can get 404,
  because the task then changes its table.
- A phone's privileges say what the person may do: only reading when they can only see the list
  or book, or when the password may only read. A change is then refused with 403 and
  `need-privileges`, which names the missing right and where (RFC 3744, section 7.1.1).
- A phone deletes as the web does, for 30 days. If it uses a name or UID of a deleted task
  again, the deleted one gets a new ID, so an undo brings it back beside the new one.
- A phone that moves a task may delete it here and add it there. The deletion is then left out of
  "Recently deleted" while a task with its UID is in a list that the person can use. Lists of
  others are not looked at, so nobody learns of them: whoever cannot use the new list sees the
  task as deleted and can bring back what they had. When it is deleted there too, each list
  shows its own. Added again to the same list, the version before is shown, because its text can
  differ. Several tasks deleted together stay one row until all of them live elsewhere.
- A deletion in an added list keeps the accounts that saw the list then (`deletion_seen_by`).
  Only they and the owner see it. The core's share events take out who lost access, or got it
  again after a share expired. Until such an event arrives, somebody whose access is given back
  can see what was deleted while they had access before, never what was deleted without them.
- A moved task is a new file with a new UID, its notes and its alarms. Its `RELATED-TO` lines
  go, so that no link in a shared list names a private task. A parent or child that stays keeps
  its line, which then names nothing, and phones show it as a task of its own.
- One request has room for 200 names in 64 KiB, one answer for 8 MiB, as for calendars. A
  request that names a file outside its list is refused as a whole with 400, before any task is
  looked up.
- Each list says `supported-calendar-component-set` `VTODO`, and privileges as in decision 9
  of `several-calendars`.
- A task to tick off is one `VTODO`. `SUMMARY` is its name, `STATUS` and `COMPLETED` whether it
  is done; without `STATUS`, `COMPLETED` or 100 percent say so, and a cancelled one counts as
  done. A change on the web replaces only these lines, a `PERCENT-COMPLETE` that is there, and
  the marks of a newer version (`DTSTAMP`, `LAST-MODIFIED`). `SEQUENCE` goes up when the date
  moves. Alarms at a fixed time then move by as many days, at the same time of the day in the
  zone of the date, or in UTC without one. All others, such as `DUE`, notes and alarms before
  the date, stay byte for byte.
- A weekly task has `DUE` as a date and `RRULE:FREQ=WEEKLY`. Its `DTSTART` is the same date,
  because a rule needs a start. One from a phone that names a time keeps it. A phone that
  completes it moves it on by one week, as **Complete** does. A phone that moves the date
  changes the date. An unassigned one goes to the person who completes it.
- Some programs keep a weekly task open and write that one week is done, in a second `VTODO`
  with its `RECURRENCE-ID`. If that is the week of the date, it counts as completing the task.
  Done and left out weeks (`EXDATE`) after the date stay in the text, and the next date skips
  them, also with **Complete** on the web. Those that are over are taken out when the date
  moves. On another weekday none of them fits any more, so all go. A single week that is open
  and says the same as the task says nothing. One that says something else leaves the task
  weekly, with its date and person, but only the phone goes on with it: Stube shows the name of
  the task and cannot say what else applies to one week. If it is the week of the date, its own
  date is shown, because the task is due then. Only the person can change in Stube, because the
  phone does not know it. A change of all weeks from one on, or of a week that the rule does not
  have, makes the task one to tick off, as below. It then has no person.
- A weekly task that an older server kept as one to tick off, because of such a tick, becomes
  weekly again with the next write from the program. It then belongs to who writes it.
- When a task gets to people who did not see it, the question adds "What you added on your
  phone, such as notes, goes with it." if its text says more than the web shows. The question
  of an assistant says so too, and comes every time, because a phone would ring for others.
- Other repeating tasks from a phone are kept and shown as a task to tick off. Only the phone
  can tick them off, because a tick by Stube would end the series: 409 `only-on-phone`. A done
  one says that it is reopened there. The texts name "your reminders or calendar app", because
  such a task can also come from a computer.
- A name that no list can hold is shown shorter, on one line, or as "(No name)". The phone
  keeps its own until somebody changes it on the web.
- Names, rename, `MKCALENDAR` and deleting a list are refused as for calendars.
- A list has room for 5,000 tasks on the phone. A new one above that is 507.

The reader for `VTODO` goes into `stube-ical`, on the same content lines as events.

How phones behave here is known from standards and documentation, not from a trial. Android
has no reminders app for CalDAV of its own. The last group tries it.

## Decisions: Contacts

### 11. Added books

As for calendars, with `books.added`, `name` and `deleted_at`, and the view `default_books`
for `Collections`. `cards.book_id` names the book, null stays Household. `/dav/contacts/<uuid>/`
is the address of an added one. Names and ETags of the two books of today do not change.

The list shows all books together, and each contact that is not in Household says its book.
Above the list are the ticks of today while there are two books. With more, a button there says
how many are shown and opens a window with a tick, the audience and a menu for each. It keeps
the room for contacts on a phone, also with 22 books.

The list at the side is not shared with Calendar and Tasks: Calendar groups by audience and
shows colours, Tasks opens one list at a time, and Contacts ticks what is shown. What they have
in common is already in `@stube/ui` (`Checkbox`, `Menu`, `itemMenu`, `Dialog`). The window with
deleted ones is the same in Tasks and Contacts, so it is `RestoreDialog` there.
Hidden books are kept in the browser. Calendar keeps this on the server because its server
expands series only for what is shown; Contacts has no such cost.

## Data

Schemas `m_tasks` and `m_contacts`, schema-only migrations:

```sql
-- m_tasks
ALTER TABLE lists
    ADD COLUMN account_id uuid,
    ADD COLUMN left_at timestamptz,
    ADD COLUMN added boolean NOT NULL DEFAULT false,
    ALTER COLUMN name SET DEFAULT 'Private',
    ADD CHECK (legacy IS NULL OR (account_id IS NULL AND NOT added));
CREATE UNIQUE INDEX lists_private ON lists (household_id, account_id)
    WHERE account_id IS NOT NULL AND NOT added;
CREATE VIEW private_lists WITH (security_invoker = true) AS
    SELECT household_id, id, account_id, left_at FROM lists
    WHERE account_id IS NOT NULL AND NOT added;
-- The keys from shopping_items and chores to lists get ON DELETE CASCADE.
-- With the phone (group 9), one new table holds href, uid and ical of both kinds of task,
-- and whether a list has to say something about that text.

-- m_contacts
ALTER TABLE books
    ADD COLUMN added boolean NOT NULL DEFAULT false,
    ADD COLUMN name text,
    ADD COLUMN deleted_at timestamptz,
    ADD CHECK (added = (name IS NOT NULL)),
    ADD CHECK (added OR deleted_at IS NULL);
-- The unique rule for account_id holds only where NOT added, and default_books shows those.
```

No row is rewritten.

**Rollback.** Restore the pre-upgrade backup and start the previous binary. It refuses the
newer schema, and would otherwise show private tasks to everyone. Export what was added first.

**Events.** Emits none. Consumes the membership and account events that `Collections` follows.
Tasks declares the capability `events` for it.

**On disk.** Tasks as JSON (RFC 8259), as today: an account export has the same three files as
a household export, `tasks/lists.json`, `tasks/shopping.json` and `tasks/chores.json`, with only
the lists that the account owns. Books as `contacts/added/<uuid>/contacts.vcf` with `book.json` beside
it for the name, as calendars.

## Problems

As in `several-calendars`, and for Tasks:

| Type | Status | When |
| --- | --- | --- |
| `urn:stube:problem:validation` | 400 | Bad name or `kind`, a person who cannot use the list, 0 or more than 100 items, Private where an added list is needed |
| `urn:stube:problem:forbidden` | 403 | Guest without a private list, missing scope, a change where the caller can only see |
| `urn:stube:problem:not-found` | 404 | Unknown, foreign or deleted list or task |
| `urn:stube:problem:conflict` | 409 | The task or list changed since it was read |
| `urn:stube:problem:insufficient-storage` | 507 | 20 added lists or books, or 5,000 tasks in a list |

## Spec amendments

- `task-lists` (accepted spec): its requirement speaks of household lists, see the delta.
- `tasks-corrections`: "moving tasks between lists" leaves its non-goals.
- `member-address-books`: "more than one private book, and sharing one with chosen people"
  leaves its non-goals and points here.

## Risks / Trade-offs

- **A query forgets the list and shows a private task.** Tasks found rows by ID alone until
  now. Group 1 changes every statement before a private list can exist, in a pull request of
  its own.
- **A released Hub app shows Private without saying what it is.** It can read, add and tick
  there. Renaming it or giving a weekly task to someone else is refused.
- **Two household kinds.** A household list of today belongs to all, and an added list that is
  shared with the household has an owner. The heading is the same, and the menu shows what a
  person may do.
- **A second account on the phone.** The QR setup hides most of it.
