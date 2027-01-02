# Design

## Context

The core can already show any object by its ID. `POST /api/v1/objects/resolve` checks `view`
and asks the module's `ObjectResolver`. Contacts and events have no access rule of their own.
Their calendar or address book decides, and search shows them through the module's
`SearchSummaries`, which checks access itself (`search-everywhere` D1 and D2).

Four facts of the code shape this design:

- A photo (`photos/asset`) and a track (`music/track`) are made from a file and have IDs of
  their own. Someone can see a photo through an album without seeing its file.
- A contact, an event or a task that moves to another collection gets a new ID.
- Contacts, events and tasks publish no events, so that private ones leave no trace. The core
  cannot learn there that an item moved or went.
- Records of modules built outside Stube have an access rule and no resolver.

## Goals / Non-Goals

Goals: one list of tags for each person, the same on every surface. No answer, count, error,
log line or export tells anyone about a private tag of someone else, or about an item that
they cannot open. Non-goals are in the proposal.

## Decisions

### D1. Two kinds of tags in the core

A tag belongs to one account or to the household. The kind never changes.

`core/tags` is a new crate `stube-tags` (`kind = "core"`) with two tables in schema `core`:

```sql
core.tags (household_id, id, owner_id NULL, name, name_key, colour NULL,
           created_by, created_at, owner_left_at NULL)
  -- owner_id NULL: a household tag
  -- two unique indexes: (household_id, owner_id, name_key) for private tags,
  -- (household_id, name_key) for those of the household
core.tag_items (household_id, tag_id, subject, shown_as, added_by, added_at)
  -- PRIMARY KEY (household_id, tag_id, subject), index (household_id, subject)
```

Both have forced row-level security by household. The service checks the owner in one
function that every read and write goes through. For anyone else a private tag is unknown,
also for the owner and the administrators of the household.

- **Names** have 1 to 50 characters, without line breaks or characters that hide text. They
  are compared without case and in Unicode form NFKC. Two tags of one owner never share a
  name. A private and a household tag may, and a private one always shows a lock.
- **Creating** a household tag never says that a member has a private one of that name.
- **Colours** are red, orange, green, teal, blue, purple and grey, from the swatches that
  calendars use. The name always stands beside the colour.
- **Limits:** 200 private tags for each person, 200 for the household, and 5,000 items that one
  person has put under one tag. Above that the answer is `insufficient-storage` (507). The last
  limit counts only the caller's own items, because a limit for the whole tag would tell how
  many items the others have.

### D2. Who may do what

| Action | Private tag | Household tag |
| --- | --- | --- |
| See it | its owner | everyone in the household, guests included |
| Put on or take off an item | its owner, if they can open the item | members who can open the item |
| Make | everyone with an account | members |
| Rename, recolour, delete | its owner | who made it, and who may `manage` the household |

"Member" means `edit` on `core/household`, which guests lack. A guest of a link has no tags
and gets `forbidden`.

An edit right on the item is not needed, because a tag does not change the item and not every
type has such a right.

Reads need the scope `core:read`, and changes `core:write`. An item counts as one that the
caller can open only when they also hold the read scope of its module, so an assistant without
`photos:read` learns nothing about photos.

Alternative: only who can edit an item may put a household tag on it. Rejected by the user,
because it needs extra rules for types without an edit right.

### D3. What can have a tag

Every object that the core can show. The service asks the type's resolver, which the core calls
only for what the caller may `view`. A type without one (contacts, events, people in photos) is
read through the module's `SearchSummaries`. A module declares nothing, so a new module has tags
from its first day.

Tags do not share the function that renders search hits. Search checks access before it renders,
and the summaries of photos and albums check nothing themselves, so asking them for an ID that a
caller sends would name a hidden photo. Search would also refuse a photo that the caller sees only
through an album. So the resolver comes first, and for a type without one the core checks the
permission of its search source first, except for a source with an audience, whose summaries check
it. The caller's `<module>:read` scope is asked for every ID.

An object that is unknown, cannot be opened or lies in a module that is off gets the same
answer: it is in `not_found`. In a request for several objects, the others are still changed,
so that one lost item does not stop a selection. An unknown tag refuses the whole request.

### D4. A file and what is made from it

A member who tags a photo expects the tag on the file. So a tag is stored on the original.

```rust
trait TagSubject { // contributed as Box<dyn TagSubject>
    fn object_type(&self) -> &'static str;                 // "photos/asset"
    fn original_type(&self) -> &'static str;               // "files/file"
    fn originals(ctx, scope, ids) -> Vec<(GlobalId, GlobalId)>; // asset -> file
    fn made_from(ctx, scope, ids) -> Vec<(GlobalId, GlobalId)>; // file -> asset
    fn unresolved(ctx, scope, ids) -> Vec<ObjectSummary>;  // none by default
}
```

Photos and Music contribute one. `subject` holds the file, and `shown_as` the object on which
the tag was first put, or nothing when that is the file itself. Access is checked on the object that the caller names and never on the
original: who sees a photo only through an album can tag it, and gets no ID of the file.

The list shows each `subject` once: as `shown_as` when the caller can open that, otherwise as
another form that they can open. `type=photos/asset` asks for that form.

The resolver of Photos leaves videos out on purpose, so that nobody can make a link to one. A
video can still have tags: `unresolved` gives the core its summary for tags only. The core asks
for it only after the same check of `view` as for every other object.

A household tag that a member puts on a photo in an album is then seen by everyone who can
open the file. That is the meaning of a household tag.

Alternative: tags on both objects, kept equal by events. Rejected: two truths that differ
until the events ran.

### D5. Items that move or go

Files, photos, tracks and records publish `*.deleted`. A subscriber to `dev.stube.*.*.deleted`
removes the rows whose `subject` it is. The trash publishes `trashed`, so rows stay and the
item is hidden until it is restored, because its resolver leaves it out.

Modules without events get a service, which Contacts, Calendar and Tasks need:

```rust
// Capability::Tags, ModuleCtx::tags()
trait Tags {
    fn moved(tx: &mut HouseholdTx, from: &GlobalId, to: &GlobalId);
    fn removed(tx: &mut HouseholdTx, ids: &[GlobalId]);
}
```

Both run in the module's transaction and accept only its own types. `moved` takes all tags
along. That shows nobody more, because every read checks access to the item. `removed` is
called when an item can no longer come back, so after the 30 days and not at the deletion.

A contact that a phone deletes and creates again is a new item without tags.

### D6. People and modules that go

- **Someone leaves the household.** Their private tags stay for 30 days, as private calendars
  do, and are there again if they return. Then a daily job deletes them. With the account they
  go at once. Household tags that they made stay, and `manage` decides about them.
- **A module's data is deleted.** `purge_data` also removes the rows of its objects.
- **A household is deleted.** Its rows go in batches, as for notifications.

### D7. Reading a tag

`GET /tags/{id}/objects` walks the rows with the newest first, checks a batch of 100 at a
time, and goes on until the page is full or no row is left. A page is short only when it is the last
one. A cursor names the last item that the page shows, and exists only when another item that
the caller can open follows. So a tag with 3,000 hidden items answers like one without items.
Cursors are sealed and bound to the tag, the caller and `type`.

After a step with fewer than 10 items that the caller can open, the next step checks 1,000, the
most that one check of access takes. Most of the time of a step does not depend on its size: with
20,000 hidden items, steps of 100 ran into the limit of 5 seconds in a debug build, and with long
steps the whole list took 0.6 seconds. A module still gets at most 100 IDs at once.

The walk is bounded by the limits of D1 and by 5 seconds. After that the whole request fails
with `internal` and a log line without IDs. It never returns a part of a page.

There is no number of items anywhere, neither in the list of tags nor in the question before
deleting. An exact number would need a check of every item, and a raw one would tell of hidden
items.

`GET /tag-assignments?objects=` takes up to 100 IDs, as `GET /shares` does, so a list of files
asks once for a page.

### D8. Words in notes

The user decided that a tag also lists the notes that hold its name as `#word`. Files knows
those words in `m_files.note_marks`. It contributes a source, and the core asks it:

```rust
trait TagWords { // contributed as Box<dyn TagWords>
    fn object_type(&self) -> &'static str;                  // "files/file"
    fn with_word(ctx, scope, word, after, limit) -> Page;   // only what the caller can open
}
```

The source checks access itself, as a `DateSource` does. Items of this kind carry
`"from": "text"` and come after those that have the tag. An item with both is listed once, as
tagged. Taking such a tag off is not offered, because the word is in the text.

A name matches when it is a valid `#word` after spaces become `-`, without case. A `#word`
never makes a tag, and `GET /tag-assignments` leaves it out.

Files is the only source now. The contribution is in the SDK because the core may not read a
module's tables, and the same tag everywhere is the cross-cutting concern it serves.

### D9. Search

`tag=<id>`, up to 5 times, keeps only what has all of them. The service reads the IDs of the
tag's items, adds the forms of D4, and search takes the list as
one more condition in every statement. `visible_to_caller!` stays in each of them, so the
filter can only make an answer smaller. Cursors include the tags.

Names of tags are not in the index. They would be found by others. The launcher and Hub offer
the caller's own tags whose name begins with the typed words, from the list they already have.

### D10. Screens

- `@stube/ui` gets `TagMark` (colour and name) and `TagPicker` (search, tick, make a tag). The
  page **Tags** and Files use them from the start, so they are shared from their first day.
  Their calls load on first use, as those for sharing do, because the shell has a budget.
- The picker shows a tag that only some of the selected items have as partly ticked.
- **Tags** is a system page on the web with the list, the tagged items by app, and the actions
  for a tag. Files links to it in its sidebar.
- Hub hosts Files, Photos and Contacts as web pages and no system page. It gets a Flutter page
  **Tags** that opens items as its search does.

### D11. Objects of modules built outside Stube

The host adds a resolver for `<module>/record` and `<module>/collection` for each module with
Records that brings none. The title of a record is its first text field that has a value, and
otherwise the title of its collection. The component itself does not change, and neither does
its WIT world. Such a module has no screens yet, so clients show the item without opening it,
and a person puts the tag on through an assistant.

### D12. Data on disk

The export of an account holds its private tags and the household's tags. The export of the
household holds only household tags. `core/tags.json` is an array:

```json
[{ "name": "Flat", "colour": "blue", "household": false,
   "items": [{ "id": "stube:files:file:…", "title": "Contract.pdf", "place": "Home › Flat" }] }]
```

Items are those that the person can open. For the household's export these are the items that
the export itself contains. Nothing is written into the files.

### D13. Traces

No tag is in the audit log, which records who may see what. A tag changes nobody's access. No
tag makes an event or an activity either. Logs never hold a name, so an error of the database
is logged by its code only, and a name that is taken is found before the database refuses it.

### D14. Migration and rollback

Groups 1, 2 and 4 each add a migration for what they use: the tags, the tagged items, and when
the owner left. None changes data. To go back, restore the backup made
before the upgrade with the previous image. Exports keep their format version, because they
only gain a file.

## WIT

`tags.wit` holds the interface `tags` (`moved`, `removed`) and the guest exports `tag-subject`
and `tag-words`, with IDs as strings and pages as records. The world `wasm-module` does not
change.

## Risks / Trade-offs

- [A household tag's name is seen by everyone] → The form says "Everyone in the household sees
  this name", and private is chosen at first.
- [A walk over many hidden items is slow, and the time it takes hints at them] → Group 2
  measures a list with 20,000 hidden items. If it takes noticeably longer than an empty tag,
  lists get the minimum time for an answer that search has.
- [A module forgets to call `moved`] → Its items lose their tags when they move. Each module
  that gets tags on its screens has a test that moves an item.
- [The server groups show a person nothing] → Groups 1 to 4 and 6 ship in one release with the
  web screens of Files.
- [A tag that is deleted cannot come back] → The question says so, and an assistant always
  asks first.

## Spec amendments

- `notes-app` D5: the list of `#tags` of a notebook stays. Group 10 adds a reference to D8.
- `search-everywhere` D1: the summaries of a source also show tagged items, not only hits.
