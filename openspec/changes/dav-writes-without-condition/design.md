# Design

## Context

`PUT` and `DELETE` in `stube-contacts/src/dav.rs` and `stube-calendar/src/dav.rs` answer 428
unless the request carries `If-None-Match: *` or one strong `If-Match`. Deleting removes the
row. Only whole added books and calendars can come back, for 30 days. Tasks already keeps
single deletions for 30 days and lists them per list under **Recently deleted**
([`several-lists`](../several-lists/specs/several-task-lists/spec.md)). This change takes over
its words, its routes and its rule on who sees an older deletion.

What Thunderbird 153.9.0esr does, from its code and from recorded requests:

- It sends neither header, for a new, a changed and a deleted contact.
- It reads the card again right after each `PUT` and keeps what the server has.
- A failed `PUT` is sent again at each sync, and stops that sync before it reads other changes.
- It sends a card that it got as 3.0 back as 3.0, with every line that it does not know. New
  cards are 4.0.

## Decisions

### 1. Only a request with neither header is new

| Request | Something is there | Nothing is there |
| --- | --- | --- |
| `PUT` or `DELETE` with `If-Match` or `If-None-Match`, also `*` or unreadable | as today | as today |
| `PUT` with neither | replaced, 204, the earlier version is kept | created, 201 |
| `DELETE` with neither | deleted, 204, kept | 404 |

`DELETE` answers 404 in an empty place so that a client which lost the first answer stops.

Group 1 creates only. Until group 3, `PUT` and `DELETE` with neither header on an existing
card still answer 428.

Whether something is there is decided in the writing transaction, under the lock that
creating a card already takes, with the row locked. Of two such creations at once, one
creates. The other finds a card: in group 1 it is answered 428; from group 3 on, a card with
the same UID is replaced with the earlier version kept, and a card with another UID is
refused with `no-uid-conflict`. An `If-Match` edit does not take the lock, so it meets the
row lock: whichever is second sees the other's revision, and the `If-Match` edit then answers
412 as today.

A card whose UID is at another address of that book is refused with `no-uid-conflict`, also
when something is at the requested address. Replacing never changes a UID.

Both new forms need `contacts:read` or `calendar:read` beside the write scope, because their
answers tell what exists. Without it `DELETE` answers 403 whether or not something is there.

### 2. vCard 4.0 becomes 3.0

A `PUT` with neither header may hold one 4.0 card. It goes through `stube_vcard`'s conversion
for the import, and then through the same checks as a 3.0 card. 2.1 stays refused, because no
client sends it here. A conversion that leaves something out refuses the card instead.

When the stored text is not the sent bytes, the answer carries no `ETag` (RFC 6352, section
6.3.2.3), so a client reads the card again. Otherwise it does, as today.

### 3. No second backslash

Stube and phones write a semicolon in a note as `\;`, as RFC 2426 asks. Thunderbird shows
`\;` and sends `\\;`. Each edit would add a backslash.

Writing a bare `;` would break the standard for every client and would not help with cards
that a phone wrote. So the repair is on the way in. When a write without a condition
replaces a card that holds `\;` and holds `\\;` nowhere, each `\\;` in the new card becomes
`\;`. A card that already holds a real backslash before a semicolon is left alone. The semicolons that separate
the parts of `N` and `ADR` have no backslash and are never touched. The cost:
a person who types exactly `\;` into such a card loses the backslash.

The same holds when the contact was deleted in the meantime and the write adds it again. Then
the new card is compared with the version of that contact that was last deleted from the same
book. Only a version that the caller could restore counts, so nobody learns of a deletion
that they may not see. Without one, the card is stored as sent.

### 4. Nothing changed, nothing kept

A `PUT` with neither header whose card, after decisions 2 and 3, says the same as the stored
one writes nothing: no new revision, no kept version, 204. "The same" is the comparison of
the import, which ignores how lines are folded and how they end. Events compare alike.
Thunderbird repeats queued edits, so this also covers the same old edit sent twice.

### 5. What is kept

| | Kept |
| --- | --- |
| Deleted on web, in Hub, over REST, MCP or DAV, with or without a condition | yes, as `deleted` |
| Replaced by a write without a condition | the version before, as `replaced` |
| Replaced by restoring (decision 7) | the version before, as `replaced` |
| Any other edit, an import that updates, a move to another book | no |
| Days taken out of a series, or a series that ends earlier | no: the series is still there |
| Events that a subscription removes or changes | no: the source owns them |
| A book or calendar deleted whole | as today, with what is kept in it |

Moving stays creating there and deleting here, and its deletion says so to the store, so that
nothing is kept. A phone moves by deleting in one book and adding in another. So a `deleted`
row is left out while a card with its UID is in a book that the caller can see, as in Tasks.
When the card is added to the same book again, for example because an older copy arrived after
the deletion, its newest 20 `deleted` rows there become `replaced`, so that they can be restored.
A row that says the same as the added card stays left out, because it has nothing to bring back.
An import does not do this: the person chose the file.
A `replaced` row is always shown, in the book where it was replaced. When its contact has moved
since, the row says nothing about that, and restoring it makes a contact in the book of the row.

**30 days:** reading and restoring ignore older rows. A daily job per household removes them,
500 rows per transaction.

**Limits:** a book or calendar holds at most 20 `replaced` rows per contact or event, and as
many rows in all as it may hold contacts (10,000) or events (20,000). So a program that
deletes a whole book can be undone. When a limit is reached, the oldest row goes, never the
newest, and the write is not refused. The guide names both limits.

### 6. Tables

Contacts, migration 0008, and Calendar, the next free number, have the same shape:

```sql
CREATE TABLE kept_cards (            -- kept_events, calendar_id
    household_id uuid NOT NULL,
    id uuid NOT NULL,                -- UUIDv7, the deletion
    book_id uuid,                    -- null: Household
    card_id uuid,                    -- the contact that it was, null: search never saw it
    href text NOT NULL,
    uid text NOT NULL,
    payload text NOT NULL,           -- with its photo
    summary jsonb,                   -- the name for the list; for events also its day
    revision bigint NOT NULL,
    reason text NOT NULL CHECK (reason IN ('deleted','replaced')),
    seen_by uuid[],                  -- null: whoever may change the book
    kept_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, id),
    FOREIGN KEY (household_id, book_id) REFERENCES books (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('kept_cards');
```

Indexes: `(household_id, book_id, id)` and `(household_id, uid)`. A table of its own, and not
a mark on `cards`, because every read of `cards` (sync, search, export, birthdays, the unique
name and UID) would otherwise have to leave rows out, and one that forgets to would show a
deleted contact.

No existing row changes. Rollback: restore the backup from before the upgrade and start the
earlier binary, which refuses a newer schema.

### 7. Restoring

Restoring takes the book's lock and then:

1. **Nothing with its UID is in the book:** the contact comes back with its ID, a higher
   revision and its old address, or a new address when another contact has the old one. An
   earlier version (`replaced`) gets a new ID: the contact went on changing after it, and search
   ignores a revision below the last one of an ID. Other deletions of the same contact in this
   book become `replaced` rows, unless they say the same.
2. **The contact is still or again there:** its current version becomes a `replaced` row, then
   the kept one takes its place. When both say the same, nothing is written.

Then the restored row goes. A book that is full answers 507 and the row stays. A kept contact
that cannot be read answers 409 `urn:stube:problem:contacts:unreadable` with a detail that it cannot be
restored, whether or not a contact with its UID is there; the row stays and nothing else
changes. Search, sync and birthdays follow as with any creation or edit, and an event gets its
reminders back; one whose time has passed does not ring.

A repeated request with the same `Idempotency-Key` gets the first answer. Without one it
answers 404, because the row is gone.

Both MCP restore tools use `always_confirm`. The question names the contact or event and the
book, and says whether a current version is replaced. The name comes last, as in the other
questions, so that it cannot stand in for the rest.

### 8. Who sees it

Listing and restoring need `edit` on the book. To everyone else the book's deletions are as
unknown as the book, or 403 when they can only see it. This also goes for a book that is itself
deleted. The private book stays its owner's alone.

**Later access:** as in Tasks, somebody who gets access to an added book does not learn what
was deleted before. `seen_by` holds the people who could see the added book at that moment,
its owner included. Who loses access is taken out, also when it is given back. Somebody who
takes a book over is not in older rows unless they saw the book then. For Private and
Household it is null, as nobody joins those by a share.

Tasks has this as `deletion_seen_by` with two event handlers. They move to
`stube_sdk::collections::added` as one helper that is given the table, and Tasks, Contacts and
Calendar use it. Tasks keeps its columns and its behavior, including its rule for an owner.

**Elsewhere:** kept rows are in no search index, sync answer, `resolve`, birthday calendar or
export. Their names and texts are in no log, activity entry, event or job.

**Gone with:** the book, 30 days after its owner left, the account when it is deleted, the
household, and the module's data. The foreign key covers the book; a test covers each.

### 9. The screens

Web and Hub show the page of the module, so one screen serves both. **Recently deleted** is in
the menu of each book and calendar that the person can change, and opens `RestoreDialog` from
`@stube/ui`. A row has the name and one line:

| | English | German |
| --- | --- | --- |
| `deleted` | Deleted on 2 January. Until 1 February. | Gelöscht am 2. Januar. Bis 1. Februar. |
| `replaced` | Version before the change on 2 January, 14:05. Until 1 February. | Fassung vor der Änderung am 2. Januar, 14:05. Bis 1. Februar. |

An event also shows its day. Restoring over an existing contact asks first and says that the
current version is kept. The dialog with deleted address books stays as it is.

## Data portability

Cards and events stay vCard 3.0 and iCalendar text in the database. Exports hold what is live.
The guide says to restore before exporting.

## Events

No new CloudEvent. Consumed for `seen_by`: `dev.stube.core.share.created`, `.updated`,
`.deleted`, `.left` and `dev.stube.core.membership.removed`.

## Risks

- **An old laptop replaces a newer contact.** That is what such a write means. The newer
  version is kept and the guide says where.
- **Storage.** Kept rows of a book are bounded by what the book itself may hold, and end after
  30 days.
- **People expect deleted to mean gone.** The guide and the question before a deletion say that
  it can come back for 30 days, from the first group that keeps anything.

## Spec amendments

- [`shared-address-book`](../shared-address-book/specs/contacts/spec.md): "Missing write protection" keeps 428 for a wildcard or unreadable condition only.
- [`member-calendars`](../member-calendars/design.md), decision 9 and the scenario for a delete: the same for CalDAV.
- [`household-calendar`](../household-calendar/design.md): the same sentence.
- [`member-address-books`](../member-address-books/specs/contact-details/spec.md): a caller with only `contacts:write` gets 403 for a deletion without a condition.

Each is made in the pull request that changes the behavior.
