# Design

## Context

Search asks the authorization engine about each object when a query runs. Files, photos and tasks have such objects. An event and a contact have none, by decision 1 of [`member-calendars`](../member-calendars/design.md): the calendar or the address book decides. That decision stays.

Search today works on a window. When it cannot list everything a person may see, which is the usual case because tasks belong to the whole household, it takes the best 500 matches of the household and then removes what the person may not see. Hidden matches therefore take places in that window. For a private calendar this is not acceptable: a member could notice that their own results get fewer. So the audience is applied before ranking and not after it.

## Goals / Non-Goals

Goals: one search for everything a member may see. No answer, count, order, message, log line or page length that depends on an item the member may not see. Non-goals are in the proposal.

## Decisions

### D1. An item is indexed with the calendar or book it is in

```rust
SearchSource::new("calendar/event", documents)
    .audience(["calendar/calendar"])      // later also "calendar/added"
    .summaries(summaries)
    .version(2)

IndexDocument::new(event_id, …).audience(calendar_id)   // stube:calendar:calendar:<id>
```

The audience is the global ID of a collection of the same module. A source that declares an audience refuses a document without one, and a source without an audience refuses a document that has one. The core checks both, so a module cannot forget it. These two are mistakes of a module, and its tests find them. **An audience of a type that the source does not name is no error.** The item is skipped: nothing is indexed, an older document of it is removed, and the write of the person or phone succeeds. The write leaves a removal in the queue, up to the revision before its own, so that an index run that read the item earlier cannot bring it back. The index run goes on with the next item and does not try this one again. When the source later names the type, its raised version indexes the item. So a new type of calendar can be added before search knows it.

The shared calendar is an audience like any other: an item that names no calendar in its table is indexed under the ID of the shared one.

A source with an audience must have summaries. The core checks no single item of it, so the summary is the only place where the item is read again with the caller's access. Startup refuses a source without them.

`core.search_documents` and `core.search_pending` get the nullable columns `audience_kind` and `audience_id`, and an index on them.

Alternatives:

- A rule for each event in the authorization engine. Rejected in `member-calendars` decision 1, for reasons that still hold.
- A list of accounts in each document. Rejected: it would be a copy of the access rules that is wrong until the next index run after each change.
- A search of its own in each module, joined in the client. Rejected: three orders, three page positions and three places that decide who sees what. An assistant would have to join them itself.

### D2. The audience is applied first, in the database

For each query the core asks the engine for the collections of each declared type on which the caller holds `view`. That is one bounded list for each type: a member has two default calendars, at most 20 added ones, and those shared with them. Every statement that reads documents then contains

```sql
AND ((d.audience_id IS NULL AND d.kind <> ALL (sources with an audience))
     OR (d.kind, d.audience_kind, d.audience_id) IN (visible collections))
```

A document of a source with an audience that names no collection matches neither part, so nobody finds it.

This covers matches, matches of similar titles, listing without words, matches by meaning, facets and snippets. The condition lives in one function that builds all of them, and a test reads the source and fails for a statement on `core.search_documents` in a query path without it.

The list is read in the transaction of the query. If the engine cannot answer, or answers "all" or more than 1,000 for a collection type, the documents of that source are left out and a warning without IDs is logged. An error never shows more.

After ranking, items with an audience are not checked one by one, because no such rule exists. Instead the module's `SearchSummaries` opens the collection with the caller's access and reads the item again. An item that is gone or no longer readable is dropped.

A page is filled only from documents that passed the condition. So the page size, the cursor, `facets` and the time to answer do not depend on a hidden item. The existing minimum time for an answer applies as today.

### D3. Access that ends, ends at once

| What happens | What search does |
| --- | --- |
| A share of a calendar ends, or the role changes | The next query does not get the collection from the engine. Nothing is rewritten |
| Someone leaves the household or becomes a guest | The same. They lose the shared collections. A guest keeps their own private one |
| The owner of a private calendar leaves | Nobody gets the collection. The documents are deleted with it after 30 days, and are found again by the owner if they return before that |
| An event moves to another calendar | The old ID is removed and the new one indexed, see below |
| A calendar is deleted, for good or for 30 days | All its documents are removed, see below. Restoring indexes them again, for the owner |
| The module is turned off | Its documents are left out, as today |

A removal is normally queued, and the queue runs within seconds. For an event that moves from the shared to a private calendar, seconds are too long: its title would still show to the others. So for a source with an audience, `Search::remove` queues the removal and also deletes the document in the caller's transaction, in that order. Whoever is writing the same document at that moment finishes first, and is then deleted. The tombstone keeps a reindex from bringing it back.

The audience is part of the document. When an item is indexed again with another audience, the old document ends with the caller's transaction, in two steps: first the waiting entry is replaced, then a document with another audience is deleted. The item is then found by nobody until the queue has run, and never by the old audience.

The order matters, and so do two statements. If the queue is writing the old entry at that moment, the first step waits for it. A single statement would look for the document in the state from before it waited, and would miss the one that was just written. The second statement sees it. An entry with a lower revision than the newest is dropped, so a late one cannot return.

`Search::remove_audience(collection)` does the same for all documents of a collection, and leaves one tombstone for the collection. Later documents that name it are skipped until `Search::restore_audience(collection)`. The module then indexes the items again, at the revision they have. The tombstone of a collection does not expire after `tombstone_days`, because a calendar can come back after 30 days. A lock on the collection makes a save wait for a removal that is not committed yet, and the reverse.

Every removal, by item, by collection, after 30 days or with an account, also deletes what was derived from the document in the same transaction: its vectors for search by meaning and its waiting entries. A vector is tied to its document by a foreign key, so it cannot outlive it. A document that is written again without vectors loses the old ones.

### D4. Revisions and existing items

The core accepts a document only with a higher revision. Events and contacts have a random ETag, which has no order. Each table gets `revision bigint`, set with `core.next_version` on every write, as Files does. This also holds after a restore from a backup, and for an ID that a phone deletes and creates again.

A contact is named by its book and a file name, and search needs a UUID. `m_contacts.cards` gets a nullable `id uuid`. New cards get one when they are written. A change or the index run gives one to older cards. A moved card gets a new one, as it gets a new name today.

The migrations change the schema only. Going back means restoring the backup made before the upgrade with the previous image, as for every migration.

An import and a restored calendar can bring 20,000 events at once, and telling search about each takes longer than a person waits. So their transaction marks the events (`events.unsearched`) and enqueues one job, which tells search about them in steps and takes the marks away. A save of a single event tells search in its own transaction.

The sources start with version 2, so the core indexes what households already have. The documents of Files, Photos, Music and Tasks do not change, and none of their versions is raised.

### D5. What a result says

| | Title | Second line | Opens |
| --- | --- | --- | --- |
| Event | its title | the next day from now, or the last one, then the calendar: "Tue 5 Jan, 14:00 · Private" | that day with the event chosen |
| Contact | the name | company or first number, then the book: "Dental practice · Household" | the contact |
| Note | the file name | its folder, as today | the note in Files |

The words of an event are its title, place and note. The words of a contact are name, nickname, company, numbers, mail and postal addresses, and note. A number is also found by all of its digits or the first ones, however it is written. Contacts itself also finds digits from the middle. A photo in a card is not indexed. Text is cut at the limit that applies to every document.

The day of an event is by the clocks of its own time zone, because the server does not know the reader's. A time in UTC says so. The year is there when it is not this one. An event without a title is called "Untitled", as in the month.

The snippet is the matching sentence, as for files. A result of a private calendar or book says **Private** in words, so that a person who shares a screen can tell.

Only the summary of a result reads the calendar's rules for repeating events. It uses the reader and its limits that the month view uses. When the limit is reached, the line shows the first day. One page of results shares the time that a month view has. When it is over, the line says only the calendar.

### D6. Opening a result

Contacts already has a path for each contact. Calendar gets `/event/<id>?day=<day>`, which opens that day with the event chosen, in the view that the person used last (day, week, work week or month). A work week has no weekend, so a link to a Saturday shows the whole week for that visit; the choice stays the work week. Where the hours are shown, Calendar scrolls to the event, and an event behind "+3" is chosen in the list of its day. The ID and the day are in the address bar and never the title. Both paths read the item with the person's access. If it is gone or was never readable, the page says "This event is not in the calendar any more." in both cases.

The server names the day by the clocks of the event, as it does not know the reader's (D5). Calendar looks at that day and the ones beside it, and opens the day of the reader. An event that the person can read and that is not there any more has moved: "This event is not on that day any more." When working out the day takes too long, the link has no day, and Calendar reads the event for its first one. Choosing another day or month drops the link from the address.

The deep link of an event is `/calendar/event/<id>?day=<day>`, and of a contact `/contacts/contact/<global ID>`. A contact link holds the new ID and not the file name, which can contain a person's name. `GET /cards/{name}` and `contacts_get_card` accept the global ID in the place of the name and look in every book of the caller, so an assistant can read what it found too. The answer names the book and the file name, which each change asks for.

Hub opens both inside its Calendar and Contacts, through the way it opens music results. A result of an app that is turned off in the household does not appear.

### D7. What changes in `member-calendars`

The pull requests of groups 2, 3 and 5 change these texts. Until each merges, the present text holds.

| Decision | Today | After |
| --- | --- | --- |
| 1. A collection decides | "Every surface uses that function: REST, MCP, CalDAV, import and export." | Search is named too. It asks the engine for the visible collections, and the summary opens the collection through that function. Items still have no rule of their own |
| 2. Existing items are the shared collection | `calendar_id IS NULL` means the shared calendar | Unchanged. In search the shared calendar is named by its ID, so a missing audience is an error and never "everyone" |
| 3. Nothing says that a private item exists | "Calendar … writes no activity, notification or search document. … A later search source must take its audience from the collection." | "Calendar emits no CloudEvents and writes no activity or notification. It writes one search document for each event, with the calendar as its audience. Search leaves out other people's before it ranks, counts or cuts a page." The test that expects no document for a private write expects exactly one, which only the owner finds |
| 4. Moving makes a new item | The old ID answers 404 for everyone | Also: the old search document is deleted in the transaction of the move |
| 5. Leaving, guests and deletion | A table of what is kept | Also: nobody finds the items during the 30 days, and their documents are deleted with the collection |

`member-address-books` refers to these decisions with "book" for "calendar". Its sentence "writes no activity, notification or search document" changes in the same way in group 3.

For a calendar that a member adds, the audience is its own type `calendar/added` from [`several-calendars`](https://github.com/cedricziel/stube/tree/spec/several-calendars/openspec/changes/several-calendars), which decides who sees it by name or as the whole household. Added calendars landed first, so the source names the type from the start. Sharing them comes later, and whichever lands second adds the test for a share that ends.

### D8. What stays visible, and to whom

- **Other members, household owners and admins:** nothing. They can start a new index run and see that it finished. The answer holds no numbers of documents.
- **An app or assistant that the member allowed:** what the member may read, within the scopes that they gave.
- **Whoever runs the server:** everything. The words of private events and contacts are in the database today, and with this change a second time in the search tables. They are also in backups, until those expire. The server needs readable text to search it. The privacy text says today that whoever runs the server can reach the stored data. The guides for calendars and contacts add "also the copy that search uses". Decided for this change on 29 December 2026.
- **Logs and metrics:** no query, title, snippet or ID of an item. The number of waiting documents is counted for the whole server, as today, and carries no household or module.
- **On devices:** Hub keeps the last query in memory only, as today, and no results.

Encrypting private items with a key that only the member holds would end this search for them, and phone sync and time ranges too. `member-calendars` decision 3 already declines it.

## Data, events and portability

Core: `core.search_documents` and `core.search_pending` get two columns. Calendar: `m_calendar.events.revision`. Contacts: `m_contacts.cards.revision` and `id`. No CloudEvent is emitted. Search consumes none in addition. Search documents are derived and not part of an export. The `.ics` and `.vcf` exports do not change.

## Contracts

`stube-sdk` grows by `SearchSource::audience`, `IndexDocument::audience`, `Search::remove_audience` and `Search::restore_audience`. All are additive: the trait methods have a default that answers "not supported", and a source without an audience behaves as before. The module contract takes the next minor version. In WIT they are a `list<string>` on the source record, an `option<string>` on the document record and two functions with a string. The `stube-module` and `stube-core-extension` skills explain when a module needs an audience.

## Work next door

- [`files-open-known-types`](../files-open-known-types/design.md) and `notes-daily-use` change how a file and a note open. A result opens whatever Files shows for it.
- `notes-app` lists notes by notebook and changes no search document. A note is a `files/file` whose name ends in `.md` or `.markdown`.
- `command-palette` plans actions in the launcher. It uses the same results.

## Risks

| Risk | Answer |
| --- | --- |
| A new query path forgets the audience | One builder for all statements, a test over the source, and a database test that puts 600 matching private events of one member beside another's single result |
| The shared calendar's ID is missing for old households | The index run opens the collections first, which makes them for everyone at once, as opening Calendar does |
| 20,000 events make the first index run long | It is paged and queued as for photos. Search answers from what is there. The time is measured in group 5 |
| Search by meaning is approximate above 50,000 vectors in one space, and hidden vectors count towards that number | No source with an audience has vectors today. The first one that wants them settles this before it ships |
| The audit shows who uses Calendar | Indexing opens no collection for one person and writes no audit row. The test that compares the audit before and after stays |
