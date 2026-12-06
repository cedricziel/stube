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

Principals with album `edit` SHALL add up to 500 assets per request (`POST …/albums/{id}/assets`, `photos_add_to_album`), only assets they can `view`, reporting others as skipped, and remove items (`POST …/assets/remove`, `photos_remove_from_album`). Added assets SHALL become viewable to album viewers. More than 50 000 items SHALL answer 409 `urn:stube:problem:photos:album-limit`. Each request SHALL record one `Add` or `Remove` activity and publish `dev.stube.photos.album.updated`.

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

### Requirement: "Album shared with you" notifications

Photos SHALL contribute the notification kind `photos.album-shared` and, when authorization publishes `dev.stube.core.share.created` for a `photos/album`, SHALL notify each recipient account (the account sharee, the members of a group sharee, or every member for a household audience) except the sharer, at most 200 per share, with the album as subject. Link shares SHALL notify nobody.

#### Scenario: Shared with one member

- **WHEN** the owner shares an album with member B as viewer
- **THEN** B receives one notification of kind `photos.album-shared` whose subject is the album, and the owner receives none

#### Scenario: Shared with the household

- **WHEN** the owner shares an album with audience `members` in a household of five
- **THEN** the four other members each receive one notification

#### Scenario: Redelivered share event

- **WHEN** the same `share.created` event is delivered twice
- **THEN** each recipient still has one notification (deduplicated by album and account)

#### Scenario: Share link

- **WHEN** the owner creates a share link for the album
- **THEN** no notification is sent

#### Scenario: Recipient no longer sees the album

- **WHEN** the share is revoked after the notification was sent and the recipient opens it
- **THEN** opening the album answers 404 with problem type `urn:stube:problem:not-found`
