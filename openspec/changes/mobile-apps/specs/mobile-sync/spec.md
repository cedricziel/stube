# Spec Delta: mobile-sync

## Purpose

Keeps the apps' local view of server data current with the least traffic: JMAP-style `/changes` states for collections that offer them (Files), per-resource ETag revalidation where a module offers that instead (Photos' timeline buckets and albums), event-stream triggers, a full resync when a state is stale, and saved items when offline.

## ADDED Requirements

### Requirement: Sync state is persisted per household

`SyncEngine` SHALL persist each registered collection's `state` and each revalidated resource's ETag per server, account and household, and SHALL store a new state or ETag in the same local transaction as the data it covers.

#### Scenario: App killed during sync

- **WHEN** the app is killed after applying the first of three `/changes` pages of a Files folder
- **THEN** on restart the stored state is the first page's `new_state`, and syncing continues from it without re-fetching the first page's objects

#### Scenario: Two households

- **WHEN** an account syncs the Photos timeline in households A and B
- **THEN** each household has its own stored bucket ETags and its own cached items

### Requirement: Incremental sync applies changes

For a collection with a stored state, the engine SHALL call the collection's `/changes` with `max_changes=500` until `has_more` is false, fetch `created` and `updated` objects in batches, and delete `destroyed` objects locally.

#### Scenario: New file on the server

- **WHEN** a file is added to a folder from the web desktop and the phone syncs that folder
- **THEN** `/changes` lists its id in `created`, the app fetches it, and it appears in the folder

#### Scenario: Object deleted elsewhere

- **WHEN** `/changes` lists an id in `destroyed`
- **THEN** the object and its cached renditions are removed locally

### Requirement: Stale states trigger a full resync

On 410 with problem type `urn:stube:problem:cannot-calculate-changes`, the engine SHALL discard the collection's state, run a full sync by pages, store the first page's state only after the last page is stored, and then delete local objects the full sync did not return.

#### Scenario: Permissions changed

- **WHEN** a folder was shared with the person, so the household's ACL epoch changed, and the app calls `/changes` with its old state
- **THEN** the server answers 410 `urn:stube:problem:cannot-calculate-changes`, the app runs a full sync, and the shared folder's files appear

#### Scenario: Interrupted full sync

- **WHEN** a full sync is interrupted after 4 of 10 pages
- **THEN** the next sync continues at page 5 and no stale state is stored in between

### Requirement: Bucket ETags revalidate the Photos timeline and album list

For Photos, which offers no `/changes` collections, the engine SHALL revalidate the timeline bucket list with `If-None-Match`, fetch only buckets whose `etag` changed or is new, replace that month's local items in one transaction, and delete local months the list no longer contains. The `GET /albums` list remains revalidated with `If-None-Match` when its own response carries an `ETag`, and refetched in full otherwise.

#### Scenario: Nothing changed

- **WHEN** the app resumes and the bucket list answers 304
- **THEN** no bucket is fetched

#### Scenario: One month changed

- **WHEN** another member adds a photo taken in November 2026 to a shared album, and the bucket list shows a new `etag` only for `2026-11`
- **THEN** the app fetches only bucket `2026-11` and the photo appears in that month

#### Scenario: Photo no longer visible

- **WHEN** an album is unshared and a bucket the app holds no longer lists an asset
- **THEN** the asset and its cached renditions disappear from the phone

#### Scenario: Scope missing

- **WHEN** a token without `photos:read` requests the bucket list and the server answers 403 `urn:stube:problem:forbidden`
- **THEN** the timeline shows "No access" with the problem title and the cached items are kept

### Requirement: Current owner album contents stay outside durable ETag sync

The current owner-contents endpoint and generated client provide plain paginated JSON without conditional request or response support. Owner-content pages, thumbnail bytes, and validators SHALL NOT be durable `BucketEtagTarget` or media-cache entries.

#### Scenario: Open or refresh current owner contents

- **WHEN** a signed-in owner opens or refreshes album contents through the current generated client
- **THEN** the client fetches page one unconditionally without `If-None-Match`, ignores any album-detail revision ETag for contents, and follows fresh response cursors

### Requirement: Future conditional owner-contents reuse is exact and temporary

If a supported conditional contents API is added, 304 MAY reuse only a live page matching the exact active session, album, query, and page. Validator and body SHALL be discarded together on Back, disposal, album or account changes; neither is persisted. During an active read, any missing conditional support, validator, or matching body, or an unusable 304, SHALL restart an unconditional fetch from page one.

#### Scenario: Conditional response matches a live page

- **WHEN** a supported contents endpoint returns 304 for the exact page still held in memory under the same active session, album, query, and cursor
- **THEN** the client reuses only that page's live representation

#### Scenario: Conditional response cannot reuse a live page

- **WHEN** conditional reads are unsupported, the validator or matching page body is absent, or a 304 cannot be paired with that body while the same contents request remains active
- **THEN** the client fetches page one unconditionally and follows its fresh cursor chain, without restoring data from the context left

### Requirement: Access loss removes local copies

A 404 `urn:stube:problem:not-found` on a collection's list or `/changes`, or on a revalidated resource, SHALL remove its local objects and state; a 403 `urn:stube:problem:forbidden` SHALL stop syncing it and mark it "No access" without deleting.

#### Scenario: Folder no longer shared

- **WHEN** the owner unshares a folder and the app syncs it
- **THEN** the server answers 404 `urn:stube:problem:not-found`, and the folder and its cached files disappear from the phone

#### Scenario: Album deleted

- **WHEN** an album the app holds answers 404 `urn:stube:problem:not-found` on revalidation
- **THEN** the album disappears from the album list

### Requirement: The event stream triggers sync

While the app is in the foreground, `stube_core` SHALL keep one household event stream open and SHALL sync a registered collection, or revalidate the Photos bucket list on any `photos/…` state, within 2 seconds of a `state` event, coalescing events that arrive within 1 second. On `reset` it SHALL resync every registered target. Hosted web modules SHALL receive state changes from this stream through the bridge instead of opening their own.

#### Scenario: Change pushed while open

- **WHEN** the Photos app is open and another member adds a photo to a shared album
- **THEN** a `state` event for a `photos/…` collection arrives and the photo appears without pull to refresh

#### Scenario: Background

- **WHEN** the app moves to the background
- **THEN** the event stream is closed and reopened with `Last-Event-ID` on return to the foreground

### Requirement: Saved items are shown offline

When requests fail with network errors, the apps SHALL show cached metadata and cached renditions with an offline banner, SHALL disable actions that need the server, and SHALL never treat a 4xx or 5xx response as offline. The media cache SHALL stay within its configured size, keeping the thumbnails of the 2,000 most recent timeline items. Owner album contents pages, thumbnails, and validators are not saved for offline use.

#### Scenario: Airplane mode

- **WHEN** the person opens the Photos app in airplane mode
- **THEN** the timeline shows cached thumbnails, an "Offline, showing saved items" banner, and "Create album" is disabled

#### Scenario: Only what was seen is saved

- **WHEN** the Photos app is offline
- **THEN** the Library lists only the months this account opened on this phone, and Retry on the banner asks the server again
- **AND** Search is not offered

#### Scenario: Home server out of reach

- **WHEN** the server does not answer the month index within 10 seconds and months are saved
- **THEN** the app shows the saved months with the banner

#### Scenario: Saved photos follow the server's answer

- **WHEN** the server lists a month with another ETag or no longer lists it, or answers that Photos is turned off
- **THEN** the app deletes that month's saved items and thumbnails, or all of them

#### Scenario: Sign-out deletes saved photos

- **WHEN** the person signs out
- **THEN** no saved month or thumbnail of that account is left on the phone, and nothing is written after the deletion
- **AND** if the deletion fails, the app says so and a later sign-in neither shows the leftovers nor keeps them once it has listed the months

#### Scenario: Server error is not offline

- **WHEN** the server answers 500 `urn:stube:problem:internal`
- **THEN** the app shows the problem view with its trace id, not the offline banner

#### Scenario: Cache limit

- **WHEN** the media cache reaches its 1 GiB limit
- **THEN** the least recently used unpinned files are removed until it is below the limit
