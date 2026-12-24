# Design

## Context

Already there: the core share routes; the `photos/album` type with a `viewer` relation; the `in_album` relation on `photos/asset`, with `view` including `in_album->view`; thumbnail, motion and original routes that check asset `view`; the purge of a removed member's tuples.

Missing: Photos has no `ObjectResolver`, so sharing an album answers 404; no `in_album` tuple is written; album reads require the owner row and intersect with the caller's library; share and membership events are specified and not published.

## Decisions

### 1. Who can be named

Accounts of household members, and the household's members (`core/household#edit`, shown as "Everyone in the household"). The household audience is evaluated at each check, so a person who joins later sees the album, and the share screen says so.

Guests see nothing in version 1. The audience above excludes them. A share naming a guest's account must grant nothing, also after a member is made a guest: `AuthzTypeDef` gains a way to mark a relation as members only, and the engine ignores an account tuple on it while the account is a guest. This is an additive SDK change. `photos/album#owner` is members only too: an owner made a guest can neither read, change, delete nor share the album, the people it was shared with keep it, it does not count as left behind, and promotion restores it. `photos/album#viewer` accepts accounts and `core/household#edit` only, without groups or links. The `editor` share role is not declared until editing by others exists.

### 2. Resolver for albums only

Photos registers an `ObjectResolver` for `photos/album`, not for `photos/asset`. That leaves the open asset decision (photos design SA-5) alone. The resolver is the switch that turns sharing on, so it ships last on the server. Sharing has no MCP tool; the exemption is written in the resolver's module documentation, because `ParityExemption` covers a tool without a route, not a route without a tool.

### 3. What is passed on

A photo is shown to others only while the album owner holds `edit` on its file. Photos declares `curate` as `source->edit` only; today it is `source->edit` or `source->share`, and photos design D7 says `edit + share`.

`share` is left out because of household managers: they hold `share` on every Files node through `household:manage`, which is for managing files and is no consent of the person who shared a photo with them to look at. Nothing else gives `share` without `edit` (a home's owner and the folders above also give `edit`), so `edit` alone draws the line, with no engine change. A manager can still change who edits a shared space, which managers control by design; that gives them no right on another member's home.

Photos writes one `in_album` tuple per passed-on photo, and one for the paired clip of a Live Photo when the owner holds `curate` on both. A photo the owner may not pass on stays in the owner's album and is counted for the share screen. A photo the owner has hidden is not passed on either.

`m_photos.album_grants` mirrors the tuples Photos wrote, so a check changes only what differs and removing a photo ends its grant in the same transaction.

The `photos.curation-check` job of photos design D7 removes a tuple when the owner no longer holds `curate`, and adds it when the owner gains it. It runs on share changes, file moves and membership changes, debounced by 30 seconds, and hourly, because an expiring share publishes no event.

A share of an album and photos a person adds to a shared one do not wait: `photos.curation-now` checks that album alone about a second later, on the default queue with priority 1 so that a phone backup's jobs do not hold it up. Its dedup key names the album, so the household's waiting check does not swallow it, and photos added one after the other are checked together. A check that reaches its budget queues the rest without delay. Removal stays in the removing transaction.

### 4. What a viewer sees

A viewer sees exactly the photos with a tuple for that album, never more through their own library. Counts, cover, order, ids, ETags and cursors are computed from that set alone, so nothing shows whether anyone else holds the same bytes.

Identical copies are shown once, as in `photos-identical-once`. The tuple is written for the listed copy only, the oldest copy the owner may pass on. A viewer who has their own copy sees the album's photo, and their own copy stays in their timeline; the album says nothing about it.

A viewer cannot favourite, archive, hide, add or remove in a shared album, and sees no file name or path. A photo seen only through an album grant, in no library of the caller, takes no flags. The album carries the owner as an account id; clients take the name from the household's member list, since modules have no name lookup.

A download by a caller without `library` is named from the time taken and the file's extension, `YYYY-MM-DD_HHMMSS.ext`. `Content-Disposition` and every other header carry that name only, never the file's own. The extension is lowercased and kept only when it is 1 to 8 ASCII letters or digits.

### 5. When access ends

Every request is checked, so a removed share, an unshared or deleted album or a removed photo answers 404 at the next request, unless another share or the viewer's library still gives the same photo.

What a device already holds cannot be recalled:

| Already there | What still works |
|---|---|
| A photo or original on screen | Stays until the view is left or reloaded |
| A video playing | The buffered part; the next range request answers 404 |
| App thumbnails | Held in memory only; dropped on reload or when the app closes |
| Browser cache | A derivative served to a caller without `library` is sent `private, no-cache`, so the browser asks again each time and gets 404 |
| A downloaded or saved copy | The viewer's own file, unaffected |

Today a derivative with a matching `v` is `private, max-age=31536000, immutable`. Task 4.3 changes that for callers who see the photo only through an album.

### 6. Trash and delete

A trashed photo leaves the album for everyone and returns on restore. A deleted photo is gone; an identical copy the owner may pass on takes its place (`photos-identical-once` hand-over). Deleting the album removes its shares and tuples and no photo.

## Decisions of 2026-12-23

1. **Originals.** Viewers can view and download originals, including the location they carry.
2. **The owner leaves the household.** Only what was already shared stays visible, and nobody gains sight of anything. An unshared album is visible to nobody. A shared album is left behind with no new owner:
   - It keeps its audience, "Everyone in the household" included, so people who join later see it because the leaver chose that.
   - **Only photos whose file is in the leaver's home stay.** Every other photo is withdrawn when the owner leaves, photos from shared spaces included: which grant let the leaver pass it on cannot be told once their tuples are purged, and the person who gave it must be able to take it back. The curation check skips the photos that stay, and no others.
   - **Nothing and nobody is ever added.** Nobody holds `share` or `edit` on the album. A viewer can still leave their share.
   - The household's owners can end it: a list of left-behind albums shows the title, who left and how many people see it ("Everyone in the household" for that audience), with no photo and no cover, and each entry can be deleted. They cannot open it unless they are in its audience.
   - **If the person comes back**, the album is theirs again with the audience it has then, and the pass-on rule applies to all its photos again, so withdrawn ones return if they may still pass them on. This needs the rejoin fix (issue #1447).
   - If the account is deleted, the album is deleted.

   Cost: a delete-only grant for the household's owners on a left-behind album, and the list. Photos must know whose home a file is in; Files events carry the space, not its owner, so Files adds that to their data.

   *Rejected:* the album passes to the household owner, who views and tidies it but adds nothing. It needs a restricted owner role and a new core permission to remove shares, and it lets the household owner see an album shared with one person only.

Decision 2 replaces `photos` task 17.2 (album hand-over). `files` task 16.3 (home hand-over) stays on hold: as written it gives the household owners every private file of the person who left, and this change does not decide what happens to a home.

Today, leaving deletes nothing and purges every tuple that names the account, so the private files, photos and albums are visible to nobody. Rejoining does not restore them (issue #1447).

## Schema, events and portability

- `m_photos`: forward-only migrations add what decision 2 needs: which albums are left behind with what they showed, and the account of a file's home. A left-behind album keeps its owner account, which says who left. The account is recorded once per home space (`home_spaces`), not on each asset: assets already record their space, so no existing row is rewritten. A replay of the Files snapshot fills it for files already there; until then a file's home is unknown, and leaving keeps nothing it cannot place. `album_grants` mirrors the grants, which are authorization tuples. Rollback: the new tables are ignored by the previous version.
- Files events gain the account a home space belongs to (additive).
- Events consumed: `dev.stube.core.share.created|updated|deleted`, `dev.stube.core.membership.created|updated|removed`, `dev.stube.core.account.deleted`, `dev.stube.files.file.*`.
- An album is left behind while its owner does not hold `delete` on it, which the membership handler and the curation check both judge under the album's row lock. Whichever sees it first records what the album shows (`left_albums`, `left_album_photos`); from then on it shows that set as far as it is in the leaver's home, so a home learned late by the Files replay brings its photos back.
- The household owners' list tells "everyone in the household" from named people with `Authz::has_subject` (module contract 1.13, additive): `list_subjects` expands a household audience into accounts. The list and delete are REST only; no MCP tool.
- `account.deleted` reaches every household the account was ever in because core never lifts a join block: only deleting the household removes one. A change that lifts blocks has to keep that record. Photos follows it even while it is switched off for the household: core events reach a switched-off module, only once.
- Portability: unchanged. Sharing writes no file.
- SDK: additive (members-only relation). The relation shape maps to the WIT interface as a boolean per relation.

## Risks

- A grant outlives the owner's right by the job delay, and by up to an hour for an expiring share.
- Albums hold up to 50 000 photos, so the first share of a large album writes many tuples. It runs as the curation job, and the album shows photos as they are granted.
