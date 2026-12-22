# Spec Delta

## Purpose

Lets members collect photos and videos into albums and share them with household members, groups, the whole household or people outside it through share links, over REST and MCP.

## ADDED Requirements

### Requirement: Albums are created, read, updated and deleted with album permissions

Household members with household `edit` SHALL create albums and become `owner`. Owners and editors SHALL edit, only owners SHALL delete and share, viewers (including share links) SHALL only view; albums SHALL be private until shared, with no implicit access for household administrators. `PATCH` SHALL require `If-Match`. Deleting an album SHALL never delete assets or files. The album MCP tools SHALL call the same services as REST.

#### Scenario: Create

- **WHEN** a member posts `{"title": "Summer 2026"}` to `/api/photos/v1/albums`
- **THEN** the response is 201 with the album, the member is its `owner`, `dev.stube.photos.album.created` is published and a `Create` activity is recorded

#### Scenario: Guest cannot create

- **WHEN** a guest posts an album
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Admin cannot read a private album

- **WHEN** a household admin requests another member's unshared album
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Viewer cannot rename

- **WHEN** a member with `viewer` sends `PATCH` with a new title
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Editor cannot delete

- **WHEN** an `editor` sends `DELETE /api/photos/v1/albums/{id}`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Stale rename

- **WHEN** an owner sends `PATCH` with an outdated `If-Match`
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed`

#### Scenario: Empty title

- **WHEN** the body has `{"title": "   "}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and pointer `/title`

#### Scenario: Retried create

- **WHEN** the create request is sent twice with `Idempotency-Key: "a1"`
- **THEN** one album exists and both responses carry its id

#### Scenario: Delete keeps photos

- **WHEN** the owner deletes an album of 40 photos
- **THEN** the 40 assets and their files still exist, the album's share links stop working and `dev.stube.photos.album.deleted` is published

#### Scenario: Delete through MCP is confirmed

- **WHEN** an agent without an unattended-write approval calls `photos_delete_album`
- **THEN** mcp-host asks for confirmation before the album is deleted, and after confirmation the result equals the REST deletion

#### Scenario: REST and MCP listing agree

- **WHEN** a member calls `photos_list_albums` with `{"filter": "shared"}` and `GET /api/photos/v1/albums?filter=shared`
- **THEN** both return the same albums with the same `role` values

### Requirement: Adding and removing assets

Principals with album `edit` SHALL add up to 500 assets per request (REST and `photos_add_to_album`), only assets on which they hold `curate` (edit or share on the source file), skipping others as `not-found` or `forbidden`, and remove items. Added assets SHALL become viewable to album viewers until the adder loses `curate`. Over 50 000 items SHALL answer 409 `urn:stube:problem:photos:album-limit`. Each request SHALL record one activity and publish `dev.stube.photos.album.updated`.

#### Scenario: Add visible and invisible assets

- **WHEN** an editor adds three assets, one of which they cannot view
- **THEN** two are added, the third is skipped with `not-found`, and the status is 200

#### Scenario: Viewers see added photos

- **WHEN** the owner adds a private photo to an album shared with member B as viewer
- **THEN** B can view the photo, its thumbnails and its original through the album

#### Scenario: Viewer cannot add

- **WHEN** a member with `viewer` posts assets to the album
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Album full

- **WHEN** an album with 49 990 items receives 20 more
- **THEN** the response is 409 with problem type `urn:stube:problem:photos:album-limit` and nothing is added

#### Scenario: Retried add

- **WHEN** the same add is retried with the same `Idempotency-Key`
- **THEN** the response replays and one activity was recorded

#### Scenario: Remove

- **WHEN** an editor removes an asset from the album
- **THEN** viewers who saw it only through the album get 404 for it

#### Scenario: REST and MCP add agree

- **WHEN** an agent calls `photos_add_to_album` with the same ids as a REST request on another album
- **THEN** both results list the same added and skipped ids

#### Scenario: View is not enough to republish

- **WHEN** a member who can only view another member's photo (through a Files view share or another album) adds it to their own album through REST or `photos_add_to_album`
- **THEN** the photo is skipped with reason `not-found` if invisible or `forbidden` if only viewable, nothing is added, and viewers of that album never see it

#### Scenario: Revoking the original grant withdraws the photo

- **WHEN** a member with edit on a shared Files folder added a photo from it to an album shared by link, and the folder owner then revokes the member's folder share
- **THEN** after the curation check runs the photo is no longer in that album and the link principal gets 404 for it

### Requirement: Album contents and counts reflect what the caller can see

`GET /api/photos/v1/albums/{id}/assets` and `photos_list_album_assets` SHALL list the album's items visible to the caller in the album's sort order with sealed cursors; album list entries SHALL count only items the caller can view and exclude items whose file is trashed.

#### Scenario: Viewer of album

- **WHEN** a viewer lists the album
- **THEN** every item is returned, because album `view` grants `view` on its items

#### Scenario: Trashed item

- **WHEN** an item's file is in Files' trash
- **THEN** it is missing from the listing and the count until restored

#### Scenario: Not shared with caller

- **WHEN** a member without access lists the album
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Albums are shared through the core sharing service

Albums SHALL be shared with accounts, groups, the household and share links only through authorization's share endpoints with the `viewer` and `editor` roles. Album options `link_allow_download` and `link_show_location` (both default false) SHALL govern share-link principals, who SHALL see the album's items and derivatives, originals only when allowed, never faces or people, and locations only when allowed.

#### Scenario: Share with the household

- **WHEN** the owner shares an album with audience `everyone`
- **THEN** every member and guest of the household can view it and its items

#### Scenario: Editor cannot share

- **WHEN** an editor tries to create a share for the album through `/api/v1/shares`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Share link

- **WHEN** the owner creates a viewer share link and an outsider redeems it
- **THEN** the outsider's link principal can list the album and fetch previews, and `GET …/original` answers 403 `urn:stube:problem:forbidden` while `link_allow_download` is false

#### Scenario: Link sees no location

- **WHEN** a link principal reads an album item and `link_show_location` is false
- **THEN** the response has no location or place fields

#### Scenario: Link limited to the album

- **WHEN** the link principal requests an asset of the household that is not in the album
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Revoked link

- **WHEN** the owner revokes the link
- **THEN** the next request with the link's token is rejected with 401 `urn:stube:problem:unauthenticated`

### Requirement: Albums are owner-only until sharing lands

Until album sharing exists, an album SHALL be private to its owner: its only tuple is `photos/album#owner`, no `in_album` tuple is written, and membership is held in a table. A read, `get` or list, SHALL need a non-guest household role, album `view` and the owner row. Counts and covers SHALL follow the caller's live `library`, and no album gives anyone access to an asset.

#### Scenario: Only the owner tuple exists

- **WHEN** a member creates an album
- **THEN** the album has exactly one tuple, `owner`, and no asset gains an `in_album` tuple

#### Scenario: Adding an asset the caller cannot hold

- **WHEN** a member adds an asset they cannot see, or one they can view but do not hold in their library
- **THEN** the first is skipped as `not-found` and the second is refused as `forbidden`

#### Scenario: A skip reason does not reveal what the album holds

- **WHEN** an owner adds a photo that the album already holds but that is now in the trash, or that the owner no longer sees or no longer holds in their library
- **THEN** it is skipped as `not-found` when it is trashed or invisible, and as `forbidden` when it is only viewable, never as `already-present`; only a photo the owner holds can be `already-present`

#### Scenario: Concurrent adds respect the limit

- **WHEN** two requests add to one album at once and together would pass 50 000 items
- **THEN** one succeeds and the other answers 409 `urn:stube:problem:photos:album-limit` with nothing added, and a request that adds nothing leaves the revision, the activity feed, the events and the changes untouched

#### Scenario: Hidden photos stay out of albums

- **WHEN** a member has hidden a photo, as their own state, that their album holds or that they try to add
- **THEN** the album's count, cover and item listing leave it out (a hidden explicit cover gives way to the next visible held photo), the add skips it as `not-found` even if the album already holds it, and an add that only skipped photos changes nothing; another account's hidden flag has no effect on the member

#### Scenario: A Live Photo counts once in an album

- **WHEN** an album holds a Live Photo's still and clip, or only its clip while the member holds the still
- **THEN** the count, the cover and the item listing treat the pair as one photo, the still, and the clip is not an entry of its own (even while the still is hidden), and adding the clip is skipped as `not-found`; a clip whose pair no longer holds, or whose still is trashed or not in the member's library, is an ordinary photo and is counted, covered and listed alike

#### Scenario: An owner removes photos from an album

- **WHEN** an owner removes 1 to 500 photos from their own album with `POST /albums/{id}/assets/remove`, `{assets}` and an `Idempotency-Key`
- **THEN** the answer is `{removed, skipped}` in the order the request named the ids, a removal takes the album's rows only (no photo, file, tuple or permission changes), and the only skip reason is `not-found`; a link principal is refused with 403, and an id that is not a photo is 400 `validation` pointing at `/assets` or `/assets/<i>`

#### Scenario: A removal shows only what the album shows

- **WHEN** an owner removes a photo that is in the trash, no longer in their library, hidden by them, a Live Photo clip withheld by its still, or not in the album at all
- **THEN** each is skipped as `not-found` and left as it was, so nothing tells a hidden or inaccessible photo, or a paired clip's id, from one the album never held

#### Scenario: Removing a still removes its clip's row

- **WHEN** an owner removes a visible still whose clip the album also holds and whose pair still holds
- **THEN** the clip's row goes in the same transaction, and the clip's id is in neither `removed` nor the event; a clip whose pair no longer holds is a photo of its own and stays until it is removed itself

#### Scenario: Removing the cover

- **WHEN** a removal takes out the photo, or the paired clip, that `cover_asset_id` names
- **THEN** `cover_asset_id` is cleared in the same transaction, the cover is the newest held photo again, and the count, derived from the held photos, drops with the removal

#### Scenario: A removal changes the revision only when it removes something

- **WHEN** a removal removes at least one photo, or removes none
- **THEN** the first bumps `revision` and `updated_at`, records one `Remove` activity (the album is its object, origin and target) and one `dev.stube.photos.album.updated` event `{revision, change: "assets-removed", assets: [removed]}`, and writes the change last; the second changes and records nothing; no `If-Match` is read, and removing and adding to one album run one after the other

#### Scenario: An owner deletes an album while albums are owner-only

- **WHEN** an owner sends `DELETE /api/photos/v1/albums/{id}`
- **THEN** the answer is 204, the album, its item rows, its tuples and its share links go in one transaction with one `dev.stube.photos.album.deleted` event and one destroyed change, and every photo and file stays; no `If-Match` is read, a retry with the same `Idempotency-Key` replays the 204 and any other repeat is `not-found`
- **AND** everyone but the owner is refused with 404, a link principal with 403, and nothing changes

#### Scenario: Deleting an album has no tool until the host can confirm it

- **WHEN** an agent lists the tools before mcp-host can ask its user to confirm a destructive call
- **THEN** `photos_delete_album` is not offered, a deliberate exception to REST and MCP parity that ends with mcp-host tasks 9.1 and 9.2

#### Scenario: A guest former owner

- **WHEN** an account that owns an album is made a guest, or loses its household role, and reads
- **THEN** `GET /albums` is 200 with no items and `GET /albums/{id}` is `not-found`

#### Scenario: The owner tuple is gone

- **WHEN** an album's row exists but its owner tuple does not
- **THEN** the owner sees it in neither the list nor `get`

#### Scenario: List filters

- **WHEN** a member lists albums with `filter=shared`, `all` or `owned`, or none
- **THEN** `shared` is empty, `all` and `owned` are the member's own albums, and another value is 400 `validation` pointing at `/filter`

#### Scenario: Reading one album of a large library

- **WHEN** `GET /albums/{id}` finds that the first 64 items it checks, newest first, are not in the caller's library, and the caller's library exceeds `max_library_set`
- **THEN** the response is 200 with `cover` `null` even when a later item is accessible, an exception to the newest-item default, and never `503`

#### Scenario: Listing albums of a large library

- **WHEN** `GET /albums` finds albums and the caller's library exceeds `max_library_set`, the limit the timeline has
- **THEN** the response is 503 with problem type `urn:stube:problem:photos:library-too-large`

#### Scenario: A cover the caller does not hold

- **WHEN** an album's explicit cover is trashed, not in the caller's library or not an item of the album
- **THEN** the album's `cover` is its newest held, live item, or `null` when it has none

### Requirement: An owner edits an album's title, description and sort while albums are owner-only

While an album is owner-only, `PATCH /albums/{id}` and `photos_update_album` SHALL let its owner change `title` (trimmed, 1 to 200 characters), `description` (at most 2000 characters, empty clears it) and `sort` (`taken_desc`, `taken_asc` or `added_desc`); a field left out is kept. A body that names no field, a value that does not fit, or any other field, a share-link setting among them, SHALL be `400` `validation` with a pointer to that field. Delete and sharing stay open.

#### Scenario: Rename

- **WHEN** an owner sends `PATCH {"title": "  Alps  "}` with `If-Match` equal to the album's `ETag`
- **THEN** the response is 200 with title `Alps`, revision one higher and the new `ETag`, and one `Update` activity, one `dev.stube.photos.album.updated` and one change were recorded

#### Scenario: A held field

- **WHEN** the body names `cover_asset_id` or `link_allow_download`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and the pointer of that field

#### Scenario: Invalid value

- **WHEN** an owner sends `PATCH {"title": "   "}` or a `sort` that is none of the three orders
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and the pointer of that field, and the album is unchanged

### Requirement: An owner chooses an album's cover while albums are owner-only

`PATCH /albums/{id}` and `photos_update_album` SHALL take an optional `cover`, the one field that may be `null`: left out keeps the cover, a global photo id chooses it, and `null` clears the choice, so the album shows its newest held photo again. Only a photo the owner's own listing shows SHALL be chosen. The cover SHALL be judged after the gate and the revision, like every value. A change SHALL record what a details edit records, with no photo id; choosing what is chosen changes nothing.

#### Scenario: Choose a cover

- **WHEN** an owner sends `PATCH {"cover": "<global id of a photo the album shows them>"}` with the current `If-Match`
- **THEN** the response is 200 with that photo as `cover`, revision one higher and the new `ETag`, `GET` and the list show the same cover, and one `Update` activity, one event and one change were recorded

#### Scenario: Clear the cover

- **WHEN** an owner sends `PATCH {"cover": null}` after choosing a cover that is not the newest photo
- **THEN** the response is 200 with the newest held photo as `cover`, and the stored choice is gone

#### Scenario: A cover left out

- **WHEN** an owner sends `PATCH {"title": "Alps"}` to an album with a chosen cover
- **THEN** the cover is the one chosen before

#### Scenario: A cover the listing does not show

- **WHEN** an owner names as `cover` a photo that is hidden, trashed, revoked, not in the album, a withheld clip, or another household's
- **THEN** each answer is the same 400 `validation` with the pointer `/cover` and one detail that names no id, so a refusal never says what the caller may not know, and the album is unchanged

#### Scenario: Not a photo id

- **WHEN** an owner names as `cover` a text that is not `stube:photos:asset:<uuid>`, or a value that is neither a string nor `null`
- **THEN** the response is 400 `validation` with the pointer `/cover` and the album is unchanged

#### Scenario: The event keeps the photo private

- **WHEN** an owner chooses or clears a cover
- **THEN** the event data holds the revision and `details-updated` and no photo id

#### Scenario: A cover that is already chosen

- **WHEN** an owner sends the cover that is chosen, or `null` when none is, with the current `If-Match`
- **THEN** the response is 200 with the album and its unchanged `ETag`, and no revision, activity, event or change was recorded

#### Scenario: A stale cover choice

- **WHEN** an owner sends a cover with the `ETag` from before another device chose a cover
- **THEN** the response is 412 and the cover the other device chose is kept

### Requirement: An edit of an album states the revision it read

`GET /albums/{id}`, the `201` of a create and the `200` of a `PATCH` SHALL carry the strong `ETag` `"<revision>"`. A `PATCH` SHALL carry `If-Match` and the tool SHALL carry `revision`: without it the REST answer is `428` `urn:stube:problem:photos:precondition-required`, and a revision that is no longer current is `412` `urn:stube:problem:precondition-failed`, each after the caller has been authorized.

#### Scenario: No precondition

- **WHEN** an owner sends `PATCH` without `If-Match`
- **THEN** the response is 428 with problem type `urn:stube:problem:photos:precondition-required` and the album is unchanged

#### Scenario: Stale revision

- **WHEN** an owner sends `PATCH` with the `ETag` of an older revision
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed` and the album is unchanged

### Requirement: `If-Match` compares strongly

`If-Match` SHALL use strong comparison (RFC 9110): `*` matches any revision and skips the check, and a weak tag never matches.

#### Scenario: Weak tag

- **WHEN** an owner sends `PATCH` with `If-Match: W/"<current revision>"`
- **THEN** the response is 412 and the album is unchanged

#### Scenario: Any revision

- **WHEN** an owner sends `PATCH` with `If-Match: *`
- **THEN** the response is 200 and the edit is applied

### Requirement: Both surfaces judge an edit in the same order

The service, not an input schema, SHALL judge every value, so `PATCH` and the tool answer a stale revision with an invalid value alike and an invalid value at the current revision with the same problem and field pointers. The tool has no idempotency key.

#### Scenario: Stale revision with an invalid value

- **WHEN** an owner sends a stale revision with a `sort` that is none of the three orders, by `PATCH` or by the tool
- **THEN** both answer 412 `precondition-failed` and the album is unchanged

#### Scenario: The host's own faults

- **WHEN** the tool is called with a wrong type or an unknown property
- **THEN** the host answers 400 `validation` before the service runs, pointing at an unknown property as `""` where REST points at the property

#### Scenario: Idempotency key on the tool

- **WHEN** a caller names an `idempotency_key` argument of `photos_update_album`
- **THEN** the host refuses it with 400 `validation` and the album is unchanged

### Requirement: Only the owner edits an album

An edit SHALL pass the gate an add has, with the album row locked until commit: a caller without a non-guest household role, another member, an administrator, a member of another household and an unknown album get `404`, a link principal `403`.

#### Scenario: Another member edits

- **WHEN** another member, an administrator, a guest or a member of another household sends `PATCH` to the album, with any `If-Match`, or a link principal does
- **THEN** the response is 404 `not-found` for the first four and 403 `forbidden` for the link, and the album is unchanged

### Requirement: An edit records what it changed and nothing else

A request that changes no stored value SHALL change nothing, with no revision, activity, event or change, and answer `200` with the album and its `ETag`. Otherwise the revision, `updated_at`, one `Update` activity, `dev.stube.photos.album.updated` with `{"revision": n, "change": "details-updated"}`, never the title or the description, and the change-log entry SHALL be recorded in one transaction. Changing `sort` SHALL end the paging cursors of the album's photos.

#### Scenario: Nothing to change

- **WHEN** an owner sends `PATCH` whose values all equal the stored ones, with the current `If-Match`
- **THEN** the response is 200 with the album and its unchanged `ETag`, and no revision, activity, event or change was recorded

#### Scenario: A new sort ends the cursors

- **WHEN** an owner changes `sort` after reading a first page of the album's photos
- **THEN** the cursor of that page is refused with 400 `validation`, and a listing from the first page lists the photos in the new order

#### Scenario: The event keeps the title private

- **WHEN** an owner renames an album
- **THEN** the event data holds the revision and `details-updated`, and neither the old nor the new title nor the description
