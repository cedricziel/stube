# Spec Delta

## Purpose

Shows identical photos and videos once in a viewer's Photos library, without changing any file.

## ADDED Requirements

### Requirement: Identical content appears once

The timeline views, their month counts and album item listings SHALL show one item for all assets the viewer may see there that have the same key. The key SHALL be the content hash; for a still with a paired clip the viewer may see, the still's hash and the clip's hash together. Assets without a content hash SHALL NOT be collapsed. No file, asset or upload SHALL be changed by collapsing.

#### Scenario: Two devices back up the same library

- **WHEN** a member's two backup folders hold the same 100 photos
- **THEN** the month counts sum to 100, each photo is listed once and Files lists 200 files

#### Scenario: Edited version

- **WHEN** a member holds a photo and an edited version of it
- **THEN** both are listed

#### Scenario: Live Photos

- **WHEN** two paired Live Photos have identical stills and identical clips
- **THEN** one item is listed and it plays motion

#### Scenario: Only the still is identical

- **WHEN** one paired Live Photo and one still without a clip have identical still bytes
- **THEN** both are listed

### Requirement: Only the viewer's copies count

Grouping SHALL use only assets the viewer may see in that surface. No response, count, id, etag or problem SHALL depend on whether anyone else holds the same content.

#### Scenario: Another member holds the same photo

- **WHEN** member B backs up a photo that member A also has, in B's private folder
- **THEN** every response to A and A's bucket etags are unchanged, and B's responses are those of a household where A does not have it

#### Scenario: Access to one copy is withdrawn

- **WHEN** a member sees a photo through a shared folder and holds an identical own copy, and the share ends
- **THEN** the member still sees one item, their own, and requests for the other asset answer 404 `urn:stube:problem:not-found`

### Requirement: The shown copy is stable

The shown copy SHALL be the visible copy with the smallest id among those whose state is not `failed`, else among all; in either case one stored in Stube SHALL come before one in a mounted folder. Every copy SHALL stay readable by its id.

#### Scenario: Later backup

- **WHEN** a second copy of a listed photo arrives
- **THEN** the listed id, its month and the bucket etag are unchanged

#### Scenario: Uploaded after it was in a mounted folder

- **WHEN** a photo of a mounted folder is listed and the member uploads the same photo
- **THEN** the uploaded copy is listed in its place, with the favourite and the album places of the other

#### Scenario: Shown file deleted in Files

- **WHEN** the member trashes the shown copy's file
- **THEN** the other copy is listed, the bucket gets a new etag, and only that one file is in the trash

#### Scenario: Link to the other copy

- **WHEN** the member reads a copy that is not listed by its id
- **THEN** it answers 200 with that asset

#### Scenario: Denied

- **WHEN** another member without access reads that id
- **THEN** the answer is 404 `urn:stube:problem:not-found`

### Requirement: Favourite and archive apply to every copy

A change through `POST /assets/state` or `photos_set_state` SHALL be written to the named asset and to every identical asset the caller holds in their library. A listed photo SHALL have a flag when any of those copies has it. The response SHALL list only the ids the request named.

#### Scenario: Unarchive

- **WHEN** a member unarchives the listed copy of an archived photo with two copies
- **THEN** it returns to the timeline once and neither copy is archived

#### Scenario: Copy arrives after archiving

- **WHEN** a new copy of an archived photo is backed up
- **THEN** the photo stays in the archive view and out of the timeline

#### Scenario: Another account is unaffected

- **WHEN** member A archives a photo that A and B both see
- **THEN** B's timeline, counts and etags are unchanged

#### Scenario: Denied

- **WHEN** a member names an asset they cannot see
- **THEN** its result is `not-found` and no copy of it is changed

#### Scenario: Retried request

- **WHEN** the request is retried with the same `Idempotency-Key`
- **THEN** the stored response is replayed and nothing is written again

#### Scenario: REST and MCP agree

- **WHEN** a member favourites a photo with `photos_set_state`
- **THEN** every held copy is favourite, as through REST

### Requirement: An album shows a photo once

Album listings, counts and covers SHALL count a group once. Adding SHALL add every identical asset the caller holds and may add, and SHALL answer `already-present` without writing when the album already holds one of them. Removing SHALL remove every identical asset the caller holds.

#### Scenario: One file of a pair is deleted

- **WHEN** a member adds a photo with two copies to an album and later trashes one file in Files
- **THEN** the album still shows the photo once

#### Scenario: Remove

- **WHEN** the owner removes the shown item
- **THEN** no copy of it appears in the album

#### Scenario: Denied

- **WHEN** a caller who is not the album owner adds or removes
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

#### Scenario: Retried request

- **WHEN** an add is retried with the same `Idempotency-Key`
- **THEN** the stored response is replayed and no row is added

#### Scenario: REST and MCP agree

- **WHEN** a member lists an album with `photos_list_album_assets`
- **THEN** the items equal the REST response

### Requirement: A remaining copy keeps flags and albums

When a copy's file is trashed, deleted or given new content, its flags and album places SHALL be added to every live asset of the same space with the same content hash. An album place SHALL be added only where the album owner may add that asset. Nothing SHALL be removed from the leaving copy, and no account SHALL gain access to anything.

#### Scenario: Replaced phone

- **WHEN** a member favourited, archived and filed photos, the same files are then backed up into a second folder, and the first folder is trashed
- **THEN** the remaining copies are favourite, archived and in the same albums

#### Scenario: Restore makes no doubles

- **WHEN** the first folder is restored
- **THEN** every photo and every album item is listed once

#### Scenario: Purge

- **WHEN** the trashed files are deleted permanently
- **THEN** the remaining copies keep their flags and albums

#### Scenario: Denied

- **WHEN** the album owner does not hold the remaining copy
- **THEN** no album row is added for it and the owner cannot read it

#### Scenario: Another space

- **WHEN** the only identical copy is in another space
- **THEN** nothing is carried to it

### Requirement: Album viewers learn nothing more

Holding every copy in an album SHALL NOT let anyone but the holder read a copy, or learn its file name or folder.

#### Scenario: Another member

- **WHEN** an owner adds a photo with two copies to an album
- **THEN** a member who could read neither copy before answers 404 `urn:stube:problem:not-found` for both

### Requirement: Lookup and search follow the collapsed library

`POST /assets/lookup` and `photos_lookup` SHALL answer the shown copy's id, and nothing when the caller has hidden any held copy. A search hit SHALL be left out only when an older copy the caller holds has the same searchable text.

#### Scenario: Search twins

- **WHEN** a member searches for a file name that two identical copies share
- **THEN** one hit is returned, through REST and `core_search` alike

#### Scenario: Copies named differently

- **WHEN** only one copy's name matches the query
- **THEN** that copy is returned

#### Scenario: Denied

- **WHEN** a member searches for a photo only another member holds
- **THEN** there is no hit
