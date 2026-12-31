# Design

## Context

`m_photos.assets` has one row per media file, with `content_blake3` for managed files. External files have none. A viewer's library is the set of asset ids on which authorization grants `library`, read live on every request. The timeline, albums and lookup all start from that set.

## Decisions

### 1. Identical means the same bytes

The key of a photo or video is its `content_blake3`. A still with a paired clip that the viewer may see has the key (still hash, clip hash); any other asset has the key (own hash, none). Assets without a hash never collapse. So:

- An edited or re-encoded version has another hash and stays its own item.
- A still with a clip and the same still without one are two items. While the second device's clip is uploading or not yet paired, the photo shows twice.
- While `live_photos_pairing` is off (a setting; on is the default, see photos SA-10), stills and clips are separate items and each collapses by its own hash.
- A clip that its still withholds stays withheld, whether that still is the shown copy or not.

### 2. Only the viewer's copies count

Groups are computed per request over the viewer's visible set: live assets with `library` (in an album, the album's items the viewer may see). No query looks for copies outside that set, so no response, count, id, etag, error or query cost depends on whether someone else holds the same bytes. Nothing group-related is stored per household.

### 3. The shown copy

The shown copy is the one with the smallest id (UUIDv7, so the first one Photos saw) whose `state` is not `failed`; if all failed, the smallest id. A later backup has a larger id and never takes over. `pending` does not count against a copy, so re-extraction does not move it. Within each of the two groups a copy stored in Stube comes before one in a mounted folder, whatever their ids: a mounted original is away when its disk is, and a link cannot open it.

It changes only when the shown file leaves the viewer's library (trashed, deleted, unshared), gets new content, or an older copy returns from the trash. Every copy stays readable by id, so links, bookmarks and album items that name a hidden copy keep working.

Items show the shown copy's own date, place, description and dimensions. Without EXIF, two copies can carry different file times; the shown one decides the month.

### 4. Delete

Photos has no delete or trash today, in web or apps; only Files does. Deleting a file there affects that file alone, so the photo stays in Photos while another copy exists.

When delete from Photos is built (`photos` task 22.1), it follows this rule:

- The confirmation lists every identical copy the person holds, by folder, and which of them they may not delete. A photo with such a copy stays in the library, and the confirmation says so before anything happens.
- Confirming trashes each deletable copy through Files (`DELETE /api/files/v1/nodes/{id}`), because Photos does not change files. A failure names the files that remain.
- Undo restores the files that action trashed.
- Restoring one file later in Files' trash brings the photo back. Restoring "all copies" from there is not proposed: Photos has no trash view, and Files restores files.

This needs a read of the copies of one asset (id, file, folder, name, may delete). It is designed with task 22.1, not added now.

### 5. State, albums and metadata

One rule: **a change to a photo applies to every identical copy the caller holds; a photo has a flag, or is in an album, when any such copy does.**

- `favourite`, `archived`, and `hidden` once it ships: written to the named asset and to every held copy; read as "any copy". A copy backed up after the change is covered by the read rule, so an archived or hidden photo does not come back.
- A hidden photo stays hidden on every route that hides it today, for every copy (binding on `photos` task 11.2c).
- Only held ids are copies. A named id the caller does not hold in their library is judged on its own: it is never a copy of another named id, and it does not change which Live Photo pair a held still belongs to.
- Albums: add writes a row for every held copy (each already passes the `curate` rule), so deleting one file in Files leaves the photo in the album. Remove deletes all of them. Listing, count and cover count a group once and show the oldest listed member.
- Description, date, place, rating: read from the shown copy. Copies can differ when only one folder has an XMP sidecar; each file keeps its own, and nothing is merged or overwritten. When editing ships (task 11.1), an edit applies to every held copy the caller may `edit`.
- People and tags: none are stored yet. A filter over them matches a group when any copy matches, and returns the shown copy.

**A copy that leaves hands its flags and albums on.** Writes reach the copies that exist then, so a later backup carries none of them. Without a hand-over, replacing a phone and deleting the old folder would lose every favourite and unarchive every archived photo.

The moment is when a copy is about to be lost: its file is trashed (alone or with a folder), deleted, or given new content. In that transaction, for each live asset in the same space with the same content hash:

- the leaving copy's `favourite`, `archived` and `hidden` rows are OR-ed into that asset's rows, for each account that still holds the leaving copy and holds that asset;
- each album that holds the leaving copy, and whose owner still holds it, gets **one** successor per content: a live copy of that content the owner holds that is already in the album, whatever its space, else the one a listing would show (not failed first, then stored in Stube, then smallest id) among those the owner holds.

"Still holds the leaving copy" is asked about its **file** (`view`), with the tuples that removed objects kept. A copy unshared earlier hands nothing on, so what the person cleared elsewhere does not come back. The file rather than the asset: removing a file deletes the asset's `source` tuple without retaining it.

One successor, because anyone who may add files to a shared space could otherwise plant many copies, trash the original and fill another person's album. Grouping shows one item anyway, and a successor that leaves hands on again.

Why then, and not when the new copy arrives: it also covers libraries that have copies already, changes made after the arrival, and a hash that arrives late. It needs no backfill and writes only when something would be lost. Nothing is taken from the leaving copy, so restoring it finds its own rows, and grouping shows one item. A flag cleared while it was in the trash comes back with it.

The handed album item keeps the time and author of the earliest item it replaces, so the album keeps its order, and a cover that named a leaving copy moves to the successor. The album's revision moves and it is announced, without an activity and without moving it up the album list; one event names at most 1,000 assets. It takes the albums' row locks, as an add does. A successor is added even past the album's item limit, or a full album would lose photos. Because rows of trashed copies stay (restoring finds them), the limit counts only rows of live photos: otherwise repeating plant-and-trash would use it up. Restoring trashed photos can therefore leave an album above the limit. Deleting a copy that was already trashed hands nothing on again, so it cannot undo what the person changed since.

It matches the own content hash, not the pair key, so the order in which a folder trash reaches a still and its clip does not matter. It does not cover a copy that arrives after the old one was deleted, or a copy in another space.

### Album viewers must learn nothing more

Albums are owner-only today: a row writes no authorization tuple, so added copies are readable by nobody new. When sharing brings the `in_album` tuples (`photos` task 13.2b), they are written for the listed copy only, so a viewer cannot read another copy's file name.

### 6. Where it applies

| Surface                                    | Behaviour                                                  |
| ------------------------------------------ | ---------------------------------------------------------- |
| Timeline, favourites, archive, month counts | one item per group                                         |
| Albums, covers, counts                     | one item per group                                         |
| `POST /assets/lookup`                      | shown copy's id; nothing when any held copy is hidden      |
| Search summaries                           | a copy is left out only if an older held copy has the same title and body; hiding one copy hides all |
| `GET /assets/{id}`, thumbnail, original, motion | unchanged for every copy                              |
| Future `GET /assets`, map, people          | one item per group                                         |
| Export, Files                              | every file                                                 |
| MCP                                        | same services, same results                                |

Apps and web need no change. They revalidate buckets by etag; a bucket whose members or effective flags change gets a new etag, so offline copies on the phone update on the next sync.

Search decides this when a hit is rendered, from the current rows, so the index stays one document per asset. Two copies with the same text can still differ in capture time within a month: a date range that holds only the newer one then finds nothing.

### 7. Cost

Each read resolves the viewer's groups once, in code: it reads the visible rows and the caller's set flags in two plain queries, then pairs and groups them. A first version did the pairing with self-joins in SQL; those turned quadratic without table statistics, and the version in code has no plan to get wrong. The result (the listed ids with the group's flags) is cached like the bucket list, under the same fingerprint of visible ids, ACL epoch and revisions, so bucket contents reuse it. A test holds the pairing rule in code equal to the SQL one.

Measured on the shipped queries: release build, PostgreSQL 19 in a throwaway container on a shared 12-CPU host, forced row security, 100 000 asset rows over 48 months, 30 % paired, statistics current, three runs each, seconds.

| Library          | Items listed | Resolution (new) | Month list  | Open a month |
| ---------------- | -----------: | ---------------: | ----------: | -----------: |
| Before this step |       77 000 |             none | 0.56 to 1.0 | 0.13 to 0.21 |
| No duplicates    |       77 000 |     0.26 to 0.31 | 0.60 to 0.62 | 0.10 to 0.12 |
| All twice        |       38 500 |     0.24 to 0.35 | 0.36 to 0.71 | 0.07 to 0.16 |

So an uncached read at 100 000 rows costs about 0.25 to 0.35 s more, for the month list and for the first month opened. A cache hit costs nothing more. One resolution is cached per viewer and library state.

**Album list.** With 100 000 album entries on one page (2 or 50 albums, release build, three runs): counting them took 0.21 to 0.41 s before and 0.18 to 0.28 s now, plus 0.29 to 0.37 s for a resolution that is not cached. The resolution is shared with the timeline.

**Hand-over.** It runs in one event handler, so it asks and writes in sets. The first version asked, one photo at a time, whether the album owner holds the copy, and took 37 s for 5 000 photos, 33 s of it asking. Core now answers that for many objects at once (`Authz::check_batch_as` and `check_removed_batch_as`, a few queries per level of the schema), and the album rows, cover, revision and announcement are one statement or event per batch. Trashing a folder of photos that are all favourites and in one album, each with a copy, the whole handler, release build, one run each on the shared host: 5 000 photos 0.9 s, 50 000 photos 14.3 s. Time grows faster than the count, and 50 000 is near the 30 s after which other Photos writes of the household fail only on a much slower host.

**Found while measuring, fixed by group 1:** the condition that withholds a paired clip was quadratic. On the real queries at 50 000 asset rows (38 500 items over 48 months, 30 % paired), forced row security, PostgreSQL 19, single runs on a shared host:

|                            | Month list, before | after  | Open a month, before | after  |
| -------------------------- | -----------------: | -----: | -------------------: | -----: |
| Statistics current         |               76 s | 0.43 s |                2.9 s | 0.09 s |

After the fix, stale statistics gave 0.58 s and 0.15 s, and a forced generic plan up to 1.5 s and 0.19 s.

PostgreSQL ran the still lookup once per clip and chose a different pass each time: every visible id as an index condition, or, with stale statistics, every file of the folder. The fix tests visibility on the clip's `motion_of` and compares the folders in a form no index serves, so the still is found by its id. No join over a materialized set and no new index was needed. Libraries without stored pairs were not affected.

### 8. Existing libraries

Collapsing is a read rule over rows that already exist, so it applies on upgrade without re-upload or backfill. Rolling back the server version shows every copy again. The only new writes are ordinary state and album rows for the other copies.

## Alternatives

- **Store a group id at ingest.** Wrong for privacy: the group differs per viewer.
- **Skip the duplicate upload in the app.** Changes what is backed up and leaves existing libraries doubled.
- **Show the newest copy.** The shown item would change on every new backup.

## Schema, events, portability

No table, column or migration. No new event. Files and sidecars are unchanged, so data stays readable without Stube.

`Authz::check_batch_as` and `check_removed_batch_as` are additive with a denying default: module contract 1.12.0, in `authz.wit` as `check-batch-as` and `check-removed-batch-as` over plain strings and records.
