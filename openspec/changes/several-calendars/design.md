# Design

## Context

[`member-calendars`](../member-calendars/design.md) gives each household one shared and
each member one private calendar. Its decisions 1 to 5 stay the base: a calendar decides
who reads, an event has no rule of its own, and a foreign calendar looks like an unknown
one. `stube_sdk::collections` makes the two and opens them. `Store::open` is the one way
to a calendar, for REST, MCP, CalDAV, import and export. It returns at most two places
today, and the screens tell them apart by `kind`.

Sharing exists in the core: `/api/v1/shares`, share events, and `SharePanel` in
`@stube/ui`, which Files and albums use. The four sharing tools accept Files only.

"Default calendar" below means Private or Household. "Added calendar" is any other.

## Goals / Non-Goals

Goals: a person keeps apart what belongs apart, decides who sees each part, and sees a
day, a week or a month of it. The promise that nobody else ever sees Private stays
whole. Non-goals are in the proposal.

## Decisions: added calendars

### 1. An added calendar has a type of its own

```rust
AuthzTypeDef::new("added")
    .relation("owner", [S::ACCOUNT])
    .relation("viewer", [S::ACCOUNT, S::HOUSEHOLD_EDIT])
    .relation("editor", [S::ACCOUNT, S::HOUSEHOLD_EDIT])
    .members_only_relation("owner")   // also viewer and editor
    .permission("edit", ["owner", "editor"])
    .permission("view", ["viewer", "edit"])
    .permission("share", ["owner"])
    .permission("delete", ["owner"])
    .visibility("view")
    .share_role("viewer", "view")
    .share_role("editor", "edit")
```

The type of the default calendars, `calendar/calendar`, is not touched. It has no share
role and no `share` permission, so no route, tool or later mistake in a screen can share
Private or change who sees Household. One type for both would rest that promise on a
check in the module. The type names no household permission, so owners and admins have
no path to an added calendar that is not shared with them.

An added calendar is named `stube:calendar:added:<id>`. Its ID in a path is the UUID, as
for the others. Clients treat a global ID as opaque; Hub's file saver learns the type.

Guests are left out by the engine: the three relations grant nothing to an account while
it is a guest. Links and groups are not accepted.

### 2. One table, and the SDK sees only its part

An event keeps naming its calendar in `calendar_id`, and null stays the Household
calendar. So a query that forgets about added calendars finds too little and never shows
an event to the wrong people. A second column for added calendars would turn the same
mistake into an event that the whole household sees.

The rows are in `calendars` with `added = true`, and the owner in `account_id`.
`stube_sdk::collections` expects at most one row for each account. It gets the view
`default_calendars`, which holds only the rows with `added = false`, by its table name:

```rust
Collections::new("calendar", "calendar", "default_calendars")
```

PostgreSQL can insert, update and delete through such a simple view. With
`security_invoker` the row-level security of the table applies to the caller. A trial on
PostgreSQL 17 on December 28, 2026 ran the statements of `collections.rs` against it:
two inserts with `ON CONFLICT DO NOTHING` made one row each, added rows with a null owner
were neither found nor changed, and another household saw nothing. The first task of
group 1 repeats this as a test.

Alternatives: a condition in `Collections` is a change to the SDK for one module. A table
of its own for added calendars loses the foreign key that deletes the events.

`added.rs` makes, opens, deletes and gives up added collections. It names the table and
the type through parameters and uses no calendar term, so moving it into the SDK for
Contacts is a move and not a rewrite.

`Store::open` asks the engine once for `view` and once for `edit`, for all calendars that
the household has and that are not deleted. It takes them in groups of at most 1,000
(`MAX_BATCH`). A place then knows whether the caller can change it. A calendar that the
caller cannot see is 404. One that they can see and not change is 403 for a write. The
scopes are checked first, as today.

### 3. Names and colours

A name has 1 to 60 characters after trimming. Control characters and characters that
hide or reorder text are refused, because names appear in questions before an
assistant's change. "Private" and "Household" in any case are refused too: a shared
calendar with the name "Private" would lie. Two calendars may have one name, since
refusing would tell what others have. The list then shows the owner's name.

Private and Household keep their names. Their names say who sees them, on phones, in
questions and in the guide, where nothing else says it. A Private that is called
"Family" would invite the mistake that the form tries to prevent.

There are eight colours, by name: `teal`, `blue`, `purple`, `pink`, `red`, `orange`,
`green` and `grey`. Each has an edge and a soft ground in `design/tokens`, for light and
dark:

| Colour | Light edge | Light ground | Dark edge | Dark ground |
| --- | --- | --- | --- | --- |
| teal | `#1b6b62` | `#d8eae5` | `#72c6b8` | `#1d3632` |
| blue | `#3767b5` | `#dfe8f7` | `#8fb4f2` | `#1d2c47` |
| purple | `#7a4fa3` | `#ece2f5` | `#c3a0e6` | `#33264a` |
| pink | `#a83f73` | `#f8e0eb` | `#ee9cc2` | `#44202f` |
| red | `#b0361c` | `#f9e2db` | `#ff9f80` | `#3d1d15` |
| orange | `#9c5800` | `#f9e6cd` | `#eeb05c` | `#3a2912` |
| green | `#3f7029` | `#e2eed9` | `#9acb7d` | `#23341a` |
| grey | `#5e564c` | `#e9e3da` | `#b8ada0` | `#38312b` |

Computed on these values: `ink` on each ground has at least 10.9:1, `ink-muted` at least
5.7:1, and each edge at least 4.4:1 on its ground and on every surface. The pairs go into
`contrast-pairs.json`, so `make tokens-check` keeps them. The server stores the name of a
colour and never a value.

Colour is never the only sign. The list, the form, the day list and the spoken name of an
event say the calendar's name, and Private keeps its lock.

The colour that a person sees is their own choice, else the calendar's. The owner sets
the calendar's colour. For the default calendars there is only the own choice: teal for
Private and blue for Household until then. Nobody then decides a colour for everyone in
a calendar that belongs to all. A new calendar starts with the first colour that the
person does not see yet.

### 4. What a person sees is their own

`calendar_display` keeps for each account and calendar whether it is hidden and the own
colour. No row means shown, in the calendar's colour. So a calendar that is newly shared
appears at once. It is on the server, so the choice is the same on every device. Nobody
else can read it, and it changes no access.

A choice ends with the access, so a calendar that somebody gets again appears as new. A
deletion does that at once. After the end of a share, or when a member leaves or becomes a
guest, it follows the event, and a daily job finds the shares that expired. What a person
chose for their own calendars waits with those.

Hiding is for the screens. The phone app has its own switches, so it still gets hidden
calendars. The answers of an assistant contain them too, unless it asks with `shown`.
The screens ask `GET /occurrences?shown=true`, so events that nobody looks at do not use
up the work that one answer may cost.

What a person has just saved or moved is never hidden from them: that one calendar is
shown again. A link or a search result shows its calendar on that page only, and the kept
choice stays. A choice that cannot be saved is put back, and the page says so.

The last view is kept in the browser, because a phone and a wide window need different
ones. The key names household and account. It holds one word and no content. When it is
missing, the default counts. It has no route or tool, since it is not data of a person.

### 5. Sharing through the core

A calendar is shared with the routes and the panel that Files and albums use. Calendar's
`ObjectResolver` answers for `calendar/added` to those who can view it.

- Subjects are accounts, or the household's members without guests. The panel offers no
  guests. A share that names a guest grants nothing, as for albums.
- "Can see" is `viewer`, "Can change" is `editor`. Both by name and through the household
  add up, and the panel says so.
- Only the owner shares. Someone who can change a calendar cannot.
- The core moves the ACL epoch with each share, change and removal, so clients resync.
- After a removal the next request of that person gets the answer for an unknown
  calendar on REST, MCP and CalDAV. Copies on their phone go away at the next refresh.

Every change that lets someone see more is a confirmed step. `SharePanel` gets
`confirmShare`, the counterpart of `confirmRemove`: a question from the module before a
share is added or a role is raised. Calendar asks: "Everyone in your household except
guests will see all 212 events in “Club”, also those marked private, and people who join
later too." or "Anna will see and can change all 212 events in “Club”." The number comes
from `GET /calendars`. The form for a new calendar makes it for its owner only and leads
to sharing afterwards. So making and sharing are never one careless step.

A person who can change a calendar puts events there under the audience it has then. The
owner can widen it later. The form tells everyone but the owner: "Anna can share this
calendar with more people."

For a calendar that follows a feed (`calendar-ics-subscriptions`), `can_change` is false for
its owner too. The owner only renames, recolours, shares, hides and ends it, and nobody can
change its events.

`GET /calendars` says `seen_by`: `you`, `household` or `people`. Someone who can change
it also gets the accounts, since they publish to them. Someone who can only see it gets
the owner and `people` without a list, as in albums.

The MCP tools `core_share`, `core_update_share`, `core_unshare` and `core_list_shares`
accept `stube:calendar:added:…` and, for it, the household as subject. They need
`calendar:write` or `calendar:read` in the current approval, as they need Files' today,
and ask each time, also under a standing approval.

For Files and every other object their question stays as it is, byte for byte: IDs and
roles. For a calendar the server adds what the screen says, in this order:

1. The consequences, as fixed text: how many events become visible or can be changed, and
   that events marked private are among them. For the household also that people who join
   later see them. When the number cannot be read, it says "all its events". A smaller
   role or the end of a share needs none of this, and its question stays as for Files.
2. Who gains it. For the household that is the fixed sentence "everyone in the household
   except guests". For a person it is the ID, then "a person who chose the name" and the
   name of the member with that ID, in quotes. Without such a member only the ID stands
   there, and the call is refused after a yes.

Everything that a person wrote stands after the fixed text, so an app that cuts a question
still shows the consequences. The name is cleaned and cut as other names in questions are.
The title of the calendar is not in the question.

Calendar writes the consequences, because only it can count. The core asks the module of
the object, through the hook that names what a call changes, and only when the app has that
module's write scope. A module that does not answer leaves the question as it is.

A display name can read like an instruction. It is therefore shown as somebody's words and
never as part of the question.

Alternative: sharing routes and tools in Calendar. They would be a second way to change
access, without the core's events, version check and panel.

**A share that names a guest** is kept, as for albums, and grants nothing until that person
is a member. The panel shows it as "Anna · guest, can't see this now", with a way to end it.

**Nobody leaves a calendar that the whole household has.** They hide it, and the menu of
such a calendar says so. Who has a share by name can end that one. Nobody is told when a
calendar is shared with them: it is in their list, with its owner's name.

**Locks.** Who may see a calendar and what exists of it change together, so they share an
order. The *household lock* is the row of the household in `core.authz_revisions`. Every
write of access takes it until commit, also an empty one. The *calendar row* is the row in
`calendars`. The household lock always comes first. Whoever holds a calendar row never asks
for the household lock, so no two of these wait for each other.

| Step | Takes, in this order | Checks under the lock |
| --- | --- | --- |
| Share, change or end a share | household lock (core) | REST: the version of a share that it changes or ends. MCP: also `share` and the approval |
| Delete | household lock, calendar row | `delete`, and not deleted yet. Takes the shares away |
| Restore | household lock, calendar row | `delete`, and deleted less than 30 days ago. Takes the shares away again |
| Owner leaves or returns | household lock (trigger of the core on memberships) | – |
| Daily job, and the events about members | household lock, calendar row | who belongs to the household, and who sees the calendar |
| Import, not the preview | household lock, then the lock for new events of the calendar | who sees the calendar, before it takes events marked private |
| Take over | the caller's lock for adding, household lock, calendar row | that it has no owner, who can change it, the caller's role at that moment, and the limit of 20 |
| Add | the caller's lock for adding, household lock | the limit of 20 |

REST looks up the object and checks `share` before it has the lock. So a share can be written
just after a deletion. It grants nothing while the calendar is deleted, and restoring takes
it away. A share that was checked just before its owner left counts as made before that.

### 6. Deleting and restoring

Only the owner deletes. The question names the calendar, the number of events and who
loses sight, and says that it can be restored for 30 days. The tool uses
`always_confirm` with the same words.

Deleting sets `deleted_at` and takes all shares away in the same transaction. The owner
relation stays. Every surface then treats the calendar as unknown, except the list with
`deleted=true`, `restore` and nothing else. Events, IDs, names and ETags stay.

Restoring brings it back **for its owner only**. The question says so. The owner shares
again if they want to. Bringing the old audience back would publish events to people
whom nobody has named for 30 days, and who may have changed role meanwhile.

The daily job deletes it for good after 30 days. A calendar that is deleted counts for
the limit of 20 until then, so that nobody fills the disk by adding and deleting. The
answer above the limit is 507 and says that deleted ones count.

### 7. When the owner leaves

Others must not lose shared events by surprise, and private ones keep the 30 days.
"Shared" means that someone else can see the calendar at that moment.

| What happens | Seen by only the owner | Shared |
| --- | --- | --- |
| Owner leaves or is removed | Nobody can read it. Kept 30 days | The others keep what they had. Nobody can share, rename or delete it |
| Owner returns within 30 days as a member | It is theirs again | It is theirs again, with the audience of that day |
| 30 days have passed, or the account is deleted | Deleted | Stays, without an owner |
| Owner becomes a guest | Waits. Not deleted, and nobody can read it | The others keep it. It waits for the owner |
| Owner becomes a member again | Theirs again | Theirs again |
| Owner had deleted it before | Deleted for good 30 days after the deletion | |
| A chosen person leaves | | Their share ends. It does not come back with them |

A guest keeps Private, as today, and none of the added ones. The engine enforces that, as
for albums. The alternative, letting a guest keep what they own, would show a guest
every event that the others add to it. Two owner relations could separate the cases, at
the cost of a second rule beside the engine. A guest's account export still contains the
added calendars that nobody else can view, so nothing of theirs is locked away. One that
others can view is left out as a whole, see decision 10.

A calendar without an owner can be taken over: "Take over this calendar" makes the
caller its owner. Anyone who can change it can do that. When nobody can change it,
anyone who can see it can. It changes no audience: only a share that names the new owner
ends, because an owner in the list of people could be shut out by themselves. It counts
for the limit of 20 of the new owner. The list says `can_take_over` for who can do it now,
because someone who only sees a calendar cannot know whether anybody can change it. The
tool asks each time. Without this
such a calendar could never be renamed, shared or deleted. Household owners get no right
of their own here, because it would show them the names of calendars they cannot see.
Taking over a subscribed calendar deletes its feed address and the name of the server that
answered last, and ends any read under way; the events stay and the calendar is stopped
until its new owner enters an address.

When 30 days have passed, the job takes the owner relation that the core keeps for a
return away before it clears `account_id`, so a later return never makes two owners. If
nobody can see a calendar without an owner any more, the job deletes it 30 days later. Until
then a person who was a guest for a while finds it again.

**What the dialogs say.** Three dialogs come before these cases. They speak of kinds of
calendars only, never of a name or a number, and they say the same to everyone, also when
there is no added calendar. The dialog for removing a member is read by somebody else, who
would otherwise learn what exists.

| Dialog | Seen by only the owner, from group 3 | Shared, from group 11 |
| --- | --- | --- |
| Leave the household (web and Hub) | "Unless you join again, your private calendar, calendars that only you can see and your private contacts are deleted after 30 days." | "Calendars that you share stay for the people who can see them." |
| Remove a member (web and Hub) | "Unless they join again, their private calendar, any calendars that only they can see and their private contacts are deleted after 30 days." | "Any calendars that they share stay for the people who can see them." |
| Delete your account (web) | "Your private calendar, calendars that only you can see and your private contacts are deleted at once, in every household." | "Calendars that you share stay for the people who can see them." |

### 8. What the authorization audit shows

Household owners and admins can read the audit. Private is made for everyone at once so
that the audit does not say who uses Calendar. An added calendar cannot hide that: it
exists because one person made it.

They learn: that a person added a calendar and when, from which app, its ID, with whom it
was shared or no longer shared and in which role, that it was taken over or is gone for good,
and that a leaver had one. The number of entries tells how many calendars someone
has. They never learn its name, its colour, how many events it has, what is in it, when
it is read, or who hides it. The ID opens nothing for them.

The guide says: "Household owners and admins can see in the record of permissions that
you added a calendar, when, and with whom you share it. They cannot see its name or what
is in it."

Names are not in logs, the audit, CloudEvents, activity or what search keeps. The result of a
search reads the name when it is shown, for a person who sees the calendar. The core's share
events carry IDs and roles only. Calendar still emits none and writes no activity.

### 9. On the phone

`/dav/calendar/household/` and `/dav/calendar/private/` keep their names and ETags. An
added calendar is `/dav/calendar/<uuid>/`, the same for everyone who sees it, and stable
when it is renamed, shared or restored. An unknown, deleted or foreign one is 404.

Every calendar has these properties (RFC 4791, section 5.2 and RFC 3744, section 5.4):

- `displayname`: its name.
- `calendar-color`: the light edge of the colour that this person sees, as `#RRGGBBFF`.
- `current-user-privilege-set`: `read` and `read-current-user-privilege-set`. Someone who
  can change the calendar also has `write-content`, `write-properties`, `bind` and
  `unbind`. Privileges say the same as what the server allows. Some clients take
  `write-properties` alone for the right to change events, so "can see" does not have it.

| The phone | Stube answers |
| --- | --- |
| Saves or deletes an event in a "can see" calendar | 403 with `DAV:need-privileges` (RFC 3744, section 7.1.1). Nothing changes |
| Changes the colour of a calendar that the person can change | The nearest of the eight becomes this person's own colour. Nobody else's changes. The phone gets the value from the palette at the next refresh |
| Changes the colour of a "can see" calendar | 403 for that property. The person picks it in Stube |
| Changes the name, the order or any other property | 403 with `cannot-modify-protected-property` (RFC 4918, section 9.2.1), 424 for the rest of the request |
| Creates a calendar with `MKCALENDAR` or `MKCOL` | 403. RFC 4791 section 5.3.1 recommends the method and does not require it |
| Deletes a calendar | 403, as today |

Nearest means the smallest distance in OKLab to the light edges, in `a` and `b` only. The
lightness and the last two digits, the opacity, are ignored: all edges are dark, so with the
lightness a light grey would become orange. An unreadable value is 409. A name is refused because others see
it, and deletion because the phone asks without naming the others.

RFC 6578 `sync-collection` from group 17 of `member-calendars` covers added calendars
too. Its token holds the ACL epoch, so a share that changes makes the phone list again.
Whichever of the two changes comes second adds the test for it.

Client behaviour is known here from standards, public documentation and bug reports, not
from a trial with phones. Group 15 tries it.

### 10. Files, moves and exports

The form, the import and **Move to …** offer every calendar that the person can change.
A new event still starts in Private. The sentence beside Save names the audience of the
chosen one. An import leaves out events marked private when anyone else can see the
target, not only for Household.

An event in a "can see" calendar opens with its fields as text, without Save, Delete and
Move. **Save as a file** stays: who can read can take a copy.

| Export | Contains |
| --- | --- |
| One calendar, `GET /calendars/{id}/export` | Any calendar that the caller can see |
| Account | Private, and the added calendars that the account owns and has not deleted. For a member they are in it shared or not. For a guest only those that nobody else can view |
| Household | Household, and added calendars that the whole household can see |

While an owner is a guest, others can go on adding events to a calendar that they share.
Its archive would show the guest what the guest cannot read in Stube. So for a guest such a
calendar is left out with its events and its `calendar.json`, and nothing names it. The job
decides this from the role and the relations at the moment when it reads the calendar, not
when the export was asked for. This rule is there before the first share is possible.

Added ones are in `calendar/added/<uuid>/`, one file for each event as stored, and
`calendar.json` with name and colour. The fixed note of the household export now says
that calendars which not everyone can see are left out. It is the same in every
household.

## Decisions: screens

### 11. One layout, wide and narrow

From 860 pixels on, a column at the left has **New event**, the calendars as checkboxes
in their colour, in the groups "Only you", "Shared with the household" and "Shared with
chosen people", and **New calendar**. A calendar that someone else owns shows that
person's name. Its menu has what this person may do: colour, rename, share, save as a
file, delete. At the right are the title, Today, previous and next, and the choice
between Day, Work week, Week and Month.

The width that counts is that of the window, and what is inside the right column goes by the
width of that column. So the month has the list of the day beside it only where both fit.
A guest with one calendar has nothing to choose: there is no column, and **New event** is
beside the title.

Below 860 pixels the list is a `Dialog` behind a **Calendars** button that says how many
are hidden. Back closes it before it leaves Calendar. An action that asks or says something
closes it first, so that there is one dialog at a time. Below 560 pixels the first view is Day, else Week. Week at that width scrolls
no page sideways: it shows the days as columns without titles on the blocks. Only a bar over
several days has room for its title. Below the hours is the list of the chosen day, as in
Month: choosing a block chooses its day and marks the event in the list, and the list opens
it. The date above a column still opens Day. Month has up to three dots in the colours of the
calendars beside the number of events, and names all of them to a screen reader.

Shared components do most of it: `Checkbox` gets `swatch`, `RadioGroup` with
`variant="chips"` is the choice of the view, `Dialog`, `MenuButton`, `TextField`,
`SharePanel`. The hour grid and the list stay local to Calendar, as first uses.

### 12. The hour grid

Day, Work week and Week are one component with one or more columns.

- **The week** starts on the day that the locale says, as in the month. The **work week**
  is its days without the locale's weekend, by the same browser data, with a fallback for
  browsers that have none: Friday and Saturday where that is the weekend, else Saturday
  and Sunday. It belongs to the week of the chosen day, also when that is on a weekend.
- **Overlapping events** share the width. Events that overlap in a chain form a group;
  each takes the first free lane. There are at most four lanes in Day and three in the
  others. When more are needed, the last lane is one button, "+3", which opens the list of
  that day.
- **Over midnight:** an event shorter than 24 hours is drawn in both columns, and its cut
  end says that it goes on. All-day events and those of 24 hours and more are bars in the
  row above, over all their days. The row shows three lines and then "+n".
- **Clock changes:** a column always has 24 hours by the clock. The server's answer has
  local time and offset. In spring the missing hour stays empty. In autumn two events in
  the repeated hour lie beside each other, and both say their offset. An event whose end
  is by the clock not after its start gets the smallest height.
- A block has at least the height of one line of text. The grid opens an hour before
  now when today is in view, else at 7:00 or at the first event when that is earlier. A line
  marks the present time.

**An empty hour.** A click or a tap on an empty place in the grid opens the form with that
day and the full hour that was hit, one hour long, in Private. 23:00 ends at midnight. In the
night when an hour is missing, that hour opens the next one, because the time does not exist.
The hour before it then ends an hour later by the clock, which is one hour long. A click that
only closes a menu opens nothing, and neither does one while the events are not loaded.
There is no dragging and no keyboard stop for each hour. With the keyboard **New event**
starts on the chosen day, as it does today. The empty places have no role and no name, so a
screen reader does not meet 24 silent targets for each day.

**After a save.** The hours open where they always do. An event that was saved, or moved in
its form, is then brought into view as one that a link leads to, without animation, or else
the "+n" that counts it. The focus stays where it goes today. A move in a menu leaves the hours
where they are, and a restored calendar has no one event to show.

**Keyboard and screen reader.** The column heads are one tab stop. Left and Right move by
a day and Page Up and Page Down by the length of the view, as arrow keys do in the month.
Enter opens Day. Below each head is a list with the day's name, and events in it are
buttons in order of start, all-day first. Their place on the hours is only visual. A
button says title, time, calendar, place and "continues". The grid itself scrolls with
the keyboard and has a name. Targets are at least 24 pixels high, 44 for touch in Day.

### 13. Much data

A view asks only for its days, with the same `GET /occurrences`. The limits of
`member-calendars` stay: 2 seconds, 64 MiB and 20,000 days for one answer. They now cover
all calendars that are shown together. When the answer is `incomplete`, or more than 20
pages of 200 are there, every view says that events are missing, and that hiding a
calendar can help. A count or "No events" is then not shown as a fact.

## Data

Schema `m_calendar`, schema-only migrations:

```sql
ALTER TABLE calendars
    ADD COLUMN added boolean NOT NULL DEFAULT false,
    ADD COLUMN name text,
    ADD COLUMN colour text,
    ADD COLUMN deleted_at timestamptz,
    ADD CHECK (added = (name IS NOT NULL) AND added = (colour IS NOT NULL)),
    ADD CHECK (added OR deleted_at IS NULL),
    DROP CONSTRAINT calendars_household_id_account_id_key;
CREATE UNIQUE INDEX calendars_default ON calendars (household_id, account_id)
    NULLS NOT DISTINCT WHERE NOT added;
CREATE VIEW default_calendars WITH (security_invoker = true) AS
    SELECT household_id, id, account_id, left_at FROM calendars WHERE NOT added;
CREATE TABLE calendar_display (
    household_id uuid NOT NULL,
    private_id uuid NOT NULL, -- the private calendar of the person who chose
    calendar_id uuid NOT NULL,
    colour text, -- group 5 adds "hidden" and lets the colour be null
    hidden boolean NOT NULL DEFAULT false,
    PRIMARY KEY (household_id, private_id, calendar_id),
    FOREIGN KEY (household_id, private_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (household_id, calendar_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
```

For an added calendar, `account_id` null means without an owner. `calendar_display` has
forced row-level security. Its rows go with the person's private calendar: when the account
is deleted, or 30 days after the membership ended. A row for a calendar of somebody else, or
for Household, goes when that person cannot see it any more. No existing row is rewritten: `calendar_id IS NULL`
stays Household.

**Rollback.** Restore the pre-upgrade backup and start the previous binary, as in
`member-calendars`. The previous binary refuses the newer schema. It would not find added
calendars, so export what was added since the backup first.

**Events.** Emits none. Consumes the membership and account events it already does, and
`share.updated`, `share.deleted` and `share.left` to forget what a person chose for a
calendar that they lost.

**On disk.** Exports hold RFC 5545 files and one `calendar.json` for each added calendar.

**Limits.** 20 added calendars for each owner, deleted ones included. 20,000 events in
each calendar, as today.

## Problems

| Type | Status | When |
| --- | --- | --- |
| `urn:stube:problem:validation` | 400 | Bad name or colour, or a default calendar where an added one is needed |
| `urn:stube:problem:forbidden` | 403 | Missing scope, a guest who adds a calendar, a change where the caller can only see, or by someone who is not the owner |
| `urn:stube:problem:not-found` | 404 | Unknown, foreign or deleted calendar, or one whose sharing ended |
| `urn:stube:problem:conflict` | 409 | Take-over of a calendar that has an owner, also one who left less than 30 days ago |
| `urn:stube:problem:insufficient-storage` | 507 | 20 added calendars, also when taking one over, or 20,000 events |

A default calendar that the caller can see answers 400 to renaming, deletion, take-over
and sharing. The core already refuses a share role that a type does not declare.

## Spec amendments

`member-calendars` changes in place, without changing what groups 1 to 16 built:

- Proposal: several calendars, colours, sharing with chosen people and week and day views
  leave its non-goals and point here.
- Design decision 1: "one private collection" is the default one; its type stays without
  a share role.
- Design decision 3: the audit does show added calendars, see decision 8.
- Design decision 4: what a person hides is kept, and only the saved calendar is shown
  again.
- Design decisions 5 and 11: added calendars follow decisions 7 and 10 here.
- Spec `member-calendars`: the list, the phone's collections, the audit and the household
  export speak of the default calendars. The list may hold more.
- Spec `calendar-agenda`: the month is one of the views.

Found while building this change:

- Decision 7: `can_take_over` in the list, and what taking over does with the share and the
  limit of the new owner.
- Data: only an added calendar can have `deleted_at`, and the table says so.
- Decision 5: the resolver for `calendar/added` is in group 1, because a question of the
  core and the save in Hub need it. `seen_by` and whether the caller can change a calendar
  come with sharing in group 8. Until then the caller owns every added calendar they see.
- Decision 3: the colour can be left out. The calendar then gets the first one that the
  person's calendars do not use.
- Problems: `insufficient-storage` reaches an assistant with its type and detail. The host
  hid it before; the change `mcp-host` says so now.
- Decision 9: until group 4, a phone did not show added calendars, and the screens and the
  assistant's question said so. The privileges also follow the scopes of the app password:
  without `calendar:write` it gets only those to read.
- Decision 9: the nearest colour ignores the lightness. By plain distance a neutral grey
  became orange.
- Decision 4 and Data: a choice hangs on the person's private calendar and not on the
  account, so it goes with it and the daily job has nothing to do.
- Decision 4, group 5: a choice also ends with the access. Without that, a calendar that is
  shared a second time could stay hidden from someone who does not remember why. The event
  comes a moment after the end of the share. Who gets the calendar back within that moment
  keeps the choice.
- Decision 4, group 5: `shown` counts for a calendar that the request names too, so the
  answer for a hidden one is empty.
- Tasks: the list at the top keeps what is hidden already in group 5, before the column of
  group 6 is there.
- Decision 12: the button for what is not drawn takes the last lane. Beside three full lanes
  of a week it had no width.
- Tasks: groups 7 and 12, the views, come before groups 5 and 6. They need nothing of them,
  and people see them most. Until group 5, hiding a calendar lasts while the page is open.
- Decision 3: when the owner gives a calendar another colour, their own choice for it ends.
  Otherwise the change would not show to them. Saving only a new name keeps the choice.
- Decision 10: up to four calendars are radio buttons, more of them a list. With more than
  one other calendar, **Move to …** is a menu.
- Decision 11: `RadioGroup` gets `swatch` here, for the choice of a colour. An added
  calendar has its menu beside its name already now.
- Calendar has no sync tokens. A phone compares ETags, and the upgrade keeps them.
- Decision 2: `added.rs` knows the name of a collection and takes further columns from the
  module, so colour stays in Calendar. Task lists and address books may have none.
- Decision 6: `GET /calendars?deleted=true` lists only deleted calendars, each with
  `restorable_until`. Restoring asks no question, because it shows nothing to anyone else;
  the tool and the screen say so. Until group 8 there are no shares that a deletion ends.
- Decision 8: a deletion and a restore change no permission, so the audit does not show
  them. It shows when a calendar is gone for good.
- Decision 7: `added.rs` follows members with a subscriber and a daily job of its own,
  `calendar.added`, because the ones of the SDK see only the default calendars.

- Decision 7: this is there before the first share. In the first plan it was in group 11, and
  an owner who left in between would have taken the calendar from everyone. A calendar that
  has lost its owner and its last viewer is kept 30 days instead of none.
- Decision 5: the order of the locks, the guest in the panel, and that nobody leaves a
  calendar of the whole household. Restoring takes shares away too, because the core checks
  a share before it has the lock.
- Decision 6: a deletion and a restore remove the shares of every member, guest and the
  household by name, because the core does not list a share that gives a guest nothing. The
  audit then shows the ends of real shares and nothing about a calendar without any.
- Decision 10: the export asks for each calendar when it reads it.
- Decision 5: `can_change` follows the scopes of the token too, so nobody is offered what
  the server refuses. A token that may not read finds only the calendars that its person can
  change, and learns nothing about the others. `people` leaves out the caller, and is there
  only while `seen_by` is `people`.
- Decision 9: the refusal of a phone's save names the privilege that is missing: `bind` for
  a new event, `write-content` for a change and `unbind` for a deletion.
- Tasks: groups 8 to 11 are built in another order, see there. The type gets its share roles
  last, so that no state of `main` has sharing without what makes it safe.

- Decision 5: the end of a share with the household says only that it ended. What is left
  differs between its members.
- Decision 5: the tools take the household only with the audience `members`, as REST does. The
  server refuses a subject that the object cannot have before it asks anyone. The schema of
  the tool cannot say so without a condition that some apps do not accept.

- Decision 5: an event that a person can only see opens as text, not as a form with disabled
  fields, which a keyboard and a screen reader would skip. It names the owner to ask.
- Decision 5: everyone gets that text first, also who can change the event. Most people open an
  event to look up when or where it is, and the form says that across a whole screen of fields.
  **Edit** opens the form, and the form leads back to the text.
- Decision 5: the question which days to change comes after **Edit** and no longer before the
  event opens, because there is nothing to choose for someone who only looks. The menu of an
  event still opens the days that it names.
- Decision 5: when a change is refused and the list of calendars says that only this calendar
  is out of reach, the page stays, keeps what was typed and names the calendar. Any other
  refusal clears the page, as before.
- Decision 5: the menu of a calendar that the whole household has offers **Hide (you cannot
  leave a household calendar)**. Who has a share by name gets **Leave calendar** instead,
  which ends that share with the core's route. The question says when they still see the
  calendar through the household.

Group 8 amends the sharing spec of the unarchived change `authorization` where it says
that the sharing tools serve Files only, in the pull request that changes them.

- Decision 11: **Change colour for you** is in the menu of Private, Household and every
  calendar of someone else. The owner of an added one changes its colour for everyone. The
  first choice there is **Calendar's own**, with the name of that colour. It removes the
  person's choice, so they follow the owner's changes again. The list has `calendar_colour`,
  the calendar's own colour, only while the person has a choice of their own. An owner who
  chose one on a phone or through an assistant gets **Change colour for you** too.
- Decision 11: Week and Work week in a narrow window have the list of the chosen day. Blocks
  without titles said nothing, and each had to be opened to know what it was.
- Decision 12: the line of the present time is behind the events, with a dot at the left edge
  of the day above them. It crossed out the words of an event.
- Decision 11: **Save as a file** for Private and Household moved from **More actions** into
  their own menus. A guest, who has no list, still finds it in **More actions**.
- Tasks: groups 6 and 13 are built together.

Found on a phone with the finished screens:

- Decision 12: the hours open an hour before now when today is in view. Before they always
  opened in the morning, so an evening on a phone began with a day that was over. For the same
  reason a new event for today starts at the next full hour and not at 09:00.
- Decision 11: in a narrow window Save and Cancel stay at the lower edge of the form, above
  the keyboard. They were below the fold on every phone. On a very low page they scroll with
  the form, because they would take the room of the fields.
- Decision 11: the calendar of an event, who sees it and **Move to …** are right below the
  times in every window. At the end of the form a person saw them only after Save.
- Decision 11: a narrow window has three lines above the hours instead of four. The title is
  short, such as "Tue 29 Dec", and names the year only when it is another one. **Calendars**
  is beside it. The page always uses the time zone of the device, so it names it there only
  after the device has changed it while the page was open.

## Measured

2026-12-29, a release build and its database on one machine with 6 cores, synthetic events, one
person with 12 added calendars and 20,000 events in all:

| What | Time |
| --- | --- |
| One answer for a week, 5 % of the events repeat weekly without an end | 27 to 33 ms |
| The whole week as the page loads it, 672 events in 4 answers | 0.12 s |
| One answer for a week when all 20,000 repeat weekly without an end | 0.37 to 0.39 s, complete |
| The list of the 14 calendars | 14 to 20 ms |
| An import of 20,000 events, 5 MB | 0.35 to 0.45 s |
| A new share by another person during that import | 0.02 to 0.31 s, at most until the import ends |
| The week or the list during that import | 20 to 50 ms |

- **Access:** the list reads the access 6 times for each added calendar after a change of
  access, and 4 times otherwise. 22 calendars take 16 to 22 ms.
- **Search after an import:** a job tells search about 1,000 to 1,400 events a second, so about
  20 seconds for 20,000. Until it is done, saving one event takes 0.1 to 0.5 s instead of
  about 10 ms. With five such imports in a row most saves took 0.3 to 1.8 s.
- **Many answers:** each answer reads the week again. All 20,000 days of the last case would
  be 100 answers of 0.4 s. No real week has that many events.

## Risks / Trade-offs

- **A person shares the wrong calendar.** Only the owner can, one share at a time, after
  a question with the number of events. Private cannot be shared at all.
- **Many calendars in one range.** A person can see up to 20 for each member of the
  household. The limits of one answer hold, and hidden ones are not read. See
  "Measured" for 12 calendars with 20,000 events in all.
- **Phones find a new calendar late**, some only when the account is added again. The
  guide already says so.
- **A phone may nag when a change of name is refused.** Group 15 tries it. If one does,
  that goes to #1829 with the client's version before anything is built for it.
- **A calendar without an owner that nobody takes over** stays readable for those who
  could read it. That is the safe side.
