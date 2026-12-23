# Design

## Context

Already there: the core share routes; the `photos/album` type with a `viewer` relation; the `in_album` relation on `photos/asset`, with `view` including `in_album->view`; thumbnail, motion and original routes that check asset `view`; the purge of a removed member's tuples.

Missing: Photos has no `ObjectResolver`, so sharing an album answers 404; no `in_album` tuple is written; album reads require the owner row and intersect with the caller's library; share and membership events are specified and not published.

## Decisions

### 1. Who can be named

Accounts of household members, and the household's members (`core/household#edit`, shown as "Everyone in the household"). The household audience is evaluated at each check, so a person who joins later sees the album, and the share screen says so.

Guests see nothing in version 1. The audience above excludes them. A share naming a guest's account must grant nothing, also after a member is made a guest: `AuthzTypeDef` gains a way to mark a relation as members only, and the engine ignores an account tuple on it while the account is a guest. This is an additive SDK change. `photos/album#viewer` accepts accounts and `core/household#edit` only, without groups or links. The `editor` share role is not declared until editing by others exists.

### 2. Resolver for albums only

Photos registers an `ObjectResolver` for `photos/album`, not for `photos/asset`. That leaves the open asset decision (photos design SA-5) alone. The resolver is the switch that turns sharing on, so it ships last on the server.

### 3. What is passed on

A photo is shown to others only while the album owner holds `edit` on its file. Photos declares `curate` as `source->edit` only; today it is `source->edit` or `source->share`, and photos design D7 says `edit + share`.

`share` is left out because of household managers: they hold `share` on every Files node through `household:manage`, which is for managing files and is no consent of the person who shared a photo with them to look at. Nothing else gives `share` without `edit` (a home's owner and the folders above also give `edit`), so `edit` alone draws the line, with no engine change. A manager can still change who edits a shared space, which managers control by design; that gives them no right on another member's home.

Photos writes one `in_album` tuple per passed-on photo, and one for the paired clip of a Live Photo when the owner holds `curate` on both. A photo the owner may not pass on stays in the owner's album and is counted for the share screen.

The `photos.curation-check` job of photos design D7 removes a tuple when the owner no longer holds `curate`, and adds it when the owner gains it. It runs on share changes, file moves and membership changes, debounced by 30 seconds, and hourly, because an expiring share publishes no event.

### 4. What a viewer sees

A viewer sees exactly the photos with a tuple for that album, never more through their own library. Counts, cover, order, ids, ETags and cursors are computed from that set alone, so nothing shows whether anyone else holds the same bytes.

Identical copies are shown once, as in `photos-identical-once`. The tuple is written for the listed copy only, the oldest copy the owner may pass on. A viewer who has their own copy sees the album's photo, and their own copy stays in their timeline; the album says nothing about it.

A viewer cannot favourite, archive, hide, add or remove in a shared album, and sees no file name or path.

A download by a caller without `library` is named from the time taken and the file's extension, `YYYY-MM-DD_HHMMSS.ext`. `Content-Disposition` and every other header carry that name only, never the file's own. The extension is lowercased and kept only when it is 1 to 8 ASCII letters or digits.

### 5. When access ends

Every request is checked, so a removed share, an unshared or deleted album or a removed photo answers 404 at the next request.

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

## Open decisions

These are with the user. The values below are the recommendation the spec is written for.

1. **Originals.** Viewers can view and download originals, including the location they carry.
2. **The owner leaves the household.** Only what was already shared passes on. An unshared album is not handed over, stays visible to nobody, returns if the person rejoins and is deleted with the account. Private files and photos stay private. A shared album passes to the household's earliest owner, under these rules:
   - **Only the leaver's own photos stay**: those whose file is in the leaver's home. Every other photo is withdrawn at the hand-over, photos from shared spaces included. Which of the leaver's grants let them pass such a photo on cannot be told once their tuples are purged, and the person who gave it must be able to take it back.
   - The curation check skips the photos that stay, and no others, for that album.
   - **The album only shrinks.** It keeps its audience, "Everyone in the household" included, so people who join later see it because the leaver chose that. The new owner views it, removes people, removes photos and deletes it. Nobody adds a person or a photo, ever. If the new owner leaves, the next earliest owner takes over under the same rules.
   - The household owner sees a shared album they take over, also one shared with one person only.

   Cost: the new owner is not the `owner` relation but a new `custodian` relation on `photos/album`, which grants view, delete and removing, and no share or edit. The core revokes another subject's share only with `share`, so it needs a separate, additive permission for removing shares. Photos must also know whose home a file is in; Files events carry the space, not its owner, so Files adds that to their data.

   **Simpler alternative:** the album stays for its audience with no new owner, and the household owner can only delete it, without opening it. It needs a delete-only relation and a list of left-behind albums by title; the core needs no new permission, but nobody can remove a single person or photo. Photos from other people's files are withdrawn there too, so both need to know whose home a file is in.

Until decision 2 is answered, `files` task 16.3 (home hand-over) and `photos` task 17.2 (album hand-over) are on hold: as written they give the household owners every private file, photo and album of the person who left.

Today, leaving deletes nothing and purges every tuple that names the account, so the private files, photos and albums are visible to nobody. Rejoining does not restore them (issue #1447).

## Schema, events and portability

- `m_photos`: a forward-only migration adds what decision 2 needs to mark a handed-over album. Nothing else; grants are authorization tuples. Rollback: the column is ignored by the previous version.
- Files events gain the account a home space belongs to (additive).
- Events consumed: `dev.stube.core.share.created|updated|deleted`, `dev.stube.core.membership.updated|removed`, `dev.stube.files.file.*`.
- Portability: unchanged. Sharing writes no file.
- SDK: additive (members-only relation). The relation shape maps to the WIT interface as a boolean per relation.

## Risks

- A grant outlives the owner's right by the job delay, and by up to an hour for an expiring share.
- Albums hold up to 50 000 photos, so the first share of a large album writes many tuples. It runs as the curation job, and the album shows photos as they are granted.
