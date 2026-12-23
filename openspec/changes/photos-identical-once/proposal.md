# Proposal

## Why

Two devices that hold the same library, such as an iPhone and an iPad with iCloud Photos, back up into two folders. The server stores the bytes once, but the Photos library lists every item twice. In a measured case, 115 items on a second device added 113 library entries. A person scrolls past everything twice and cannot tell which of the two to favourite or add to an album.

## What Changes

**Outcome:** a member sees each identical photo or video once in Photos. **Proof:** after the second device backs up, the month counts stay as they were and every tile appears once, while Files still shows both files.

- Photos collapses assets with identical content, at read time, among the assets the viewer may see. Nothing is stored, deleted or uploaded again.
- A Live Photo collapses only when both its still and its clip are identical.
- Favourite, archive and hidden apply to the photo: a change is written to every copy the caller holds, and the shown photo has a flag when any copy has it.
- Albums show a photo once; adding and removing act on every copy the caller may add.
- A copy that is trashed or deleted hands its flags and albums to the identical copies that remain.
- Search and hash lookup follow the same rule.
- Delete from Photos is not shipped yet. This change fixes the rule it must follow: it trashes every identical copy the person may delete, and says so first.

## Module or core

Module `photos` only. No core, SDK or Files change.

## REST and MCP

No endpoint or tool is added. These change what they return or write, identically over both, because they share services: the timeline bucket list and bucket contents, `POST /assets/state` and `photos_set_state`, `POST /assets/lookup` and `photos_lookup`, the album list, read, items, add and remove routes and their tools, and `photos/asset` search summaries. `GET /assets/{id}`, its thumbnail, motion and original routes keep answering for every copy.

## Standard

None applies. "Identical" is byte identity by the BLAKE3 hash that blob storage already computes.

## Non-goals

- Similar-looking photos, re-encodes, resized or edited versions.
- Deleting, merging or linking files. Files shows every file.
- External mount files, which have no content hash.
- A "duplicates" screen, a setting to turn collapsing off, or a copy count in the apps.
- Stopping a device from uploading a copy, or from uploading a deleted photo again.
- Merging metadata read from the files (description, date, place) between copies.

## Capabilities

### New Capabilities

- `photo-identical-copies`: identical content appears once in a viewer's Photos library.

### Modified Capabilities

- None as a delta: `photos` is not archived. Its `photo-timeline` and `photos-web-ui` specs get a one-paragraph pointer each.

## Impact

- `server/crates/stube-photos`: timeline, albums, state, lookup, search summaries. No migration, no API schema change, no app change.
- A bucket list that misses the cache costs more; see design, "Cost".
