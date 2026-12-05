# Spec Delta: mobile-sync

## Purpose

Keeps the apps' local view of server collections current with the least traffic, by persisting JMAP-style collection states, applying `/changes` when the event stream signals them, recovering from stale states with a full resync, and showing saved items when offline.

## ADDED Requirements

### Requirement: Collection states are persisted per household

`SyncEngine` SHALL persist each registered collection's `state` per server, account and household, and SHALL store a new state in the same local transaction as the changes it covers.

#### Scenario: App killed during sync

- **WHEN** the app is killed after applying the first of three `/changes` pages
- **THEN** on restart the stored state is the first page's `new_state`, and syncing continues from it without re-fetching the first page's objects

#### Scenario: Two households

- **WHEN** an account syncs `photos/asset` in households A and B
- **THEN** each household has its own stored state and its own cached objects

### Requirement: Incremental sync applies changes

With a stored state, the engine SHALL call the collection's `/changes` with `max_changes=500` until `has_more` is false, fetch `created` and `updated` objects in batches, and delete `destroyed` objects locally.

#### Scenario: New photo on the server

- **WHEN** a photo is added from the web desktop and the phone syncs
- **THEN** `/changes` lists its id in `created`, the app fetches it, and it appears at the top of the timeline

#### Scenario: Object deleted elsewhere

- **WHEN** `/changes` lists an id in `destroyed`
- **THEN** the object and its cached renditions are removed locally

### Requirement: Stale states trigger a full resync

On 410 with problem type `urn:stube:problem:cannot-calculate-changes`, the engine SHALL discard the collection's state, run a full sync by pages, store the first page's state only after the last page is stored, and then delete local objects the full sync did not return.

#### Scenario: Permissions changed

- **WHEN** an album was shared with the person, so the household's ACL epoch changed, and the app calls `/changes` with its old state
- **THEN** the server answers 410 `urn:stube:problem:cannot-calculate-changes`, the app runs a full sync, and the shared album's photos appear

#### Scenario: Interrupted full sync

- **WHEN** a full sync is interrupted after 4 of 10 pages
- **THEN** the next sync continues at page 5 and no stale state is stored in between

### Requirement: Access loss removes local copies

A 404 `urn:stube:problem:not-found` on a collection's list or `/changes` SHALL remove that collection's local objects and state; a 403 `urn:stube:problem:forbidden` SHALL stop syncing it and mark it "No access" without deleting.

#### Scenario: Album no longer shared

- **WHEN** the owner unshares an album and the app syncs that album's collection
- **THEN** the server answers 404 `urn:stube:problem:not-found`, and the album and its cached photos disappear from the phone

#### Scenario: Scope missing

- **WHEN** a token without `photos:read` syncs `photos/asset`
- **THEN** the server answers 403 `urn:stube:problem:forbidden`, and the timeline shows "No access" with the problem title

### Requirement: The event stream triggers sync

While the app is in the foreground, `stube_core` SHALL keep the household event stream open and SHALL sync a registered collection within 2 seconds of a `state` event naming it, coalescing events that arrive within 1 second. On `reset` it SHALL run a full resync of every registered collection.

#### Scenario: Change pushed while open

- **WHEN** the Photos app is open and another member adds a photo to a shared album
- **THEN** a `state` event for `photos/asset` arrives and the photo appears without pull to refresh

#### Scenario: Background

- **WHEN** the app moves to the background
- **THEN** the event stream is closed and reopened with `Last-Event-ID` on return to the foreground

### Requirement: Saved items are shown offline

When requests fail with network errors, the apps SHALL show cached metadata and cached renditions with an offline banner, SHALL disable actions that need the server, and SHALL never treat a 4xx or 5xx response as offline. The media cache SHALL stay within its configured size, keeping the thumbnails of the 2,000 most recent timeline items.

#### Scenario: Airplane mode

- **WHEN** the person opens the Photos app in airplane mode
- **THEN** the timeline shows cached thumbnails, an "Offline, showing saved items" banner, and "Create album" is disabled

#### Scenario: Server error is not offline

- **WHEN** the server answers 500 `urn:stube:problem:internal`
- **THEN** the app shows the problem view with its trace id, not the offline banner

#### Scenario: Cache limit

- **WHEN** the media cache reaches its 1 GiB limit
- **THEN** the least recently used unpinned files are removed until it is below the limit
