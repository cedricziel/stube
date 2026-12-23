# Spec Delta

## Purpose

Gives every member a fast, scrubbable timeline of the photos and videos they can see, that clients can cache and keep in sync by month, over REST and MCP.

## ADDED Requirements

### Requirement: The timeline contains the caller's library

A principal's timeline SHALL contain the assets on which it holds `library` (from `view` on the source file), minus trashed assets, motion partners and the caller's archived and hidden assets; views `favourites`, `archive` and `hidden` SHALL select by the caller's state. Album-only access SHALL NOT put an asset in the timeline. Identical content is listed once (change `photos-identical-once`).

#### Scenario: Shared household folder

- **WHEN** member A's file is in a Files folder shared with member B
- **THEN** the asset appears in both A's and B's timelines

#### Scenario: Album-only access

- **WHEN** member A adds a private photo to an album shared with member B
- **THEN** B sees the photo in the album but not in B's timeline

#### Scenario: Private photo of another member

- **WHEN** member A uploads a photo to A's private folder
- **THEN** it never appears in member B's timeline, buckets, counts or etags

#### Scenario: Unshared folder disappears

- **WHEN** A stops sharing the folder with B in Files
- **THEN** B's next bucket list no longer counts those assets and the affected buckets have new etags, without any Photos event

### Requirement: Month buckets with per-viewer etags

`GET /api/photos/v1/timeline/buckets` and `photos_timeline` SHALL return every non-empty month (`YYYY-MM` of the local capture time) of the requested view and kind, newest first, each with its count of visible assets and an etag that changes exactly when the visible membership, an asset's revision or the caller's state of an asset in that month changes. The response SHALL carry a strong `ETag` over the bucket etags and answer `304` to a matching `If-None-Match`.

#### Scenario: Scrubber data for twenty years

- **WHEN** a member with 60 000 assets across 240 months requests the bucket list
- **THEN** the response lists 240 buckets with counts summing to 60 000, without asset items

#### Scenario: Nothing changed

- **WHEN** the client sends `If-None-Match` with the previous `ETag` and nothing it can see changed
- **THEN** the response is 304

#### Scenario: One photo added

- **WHEN** a photo taken in 2026-07 is added to the caller's library
- **THEN** only the `2026-07` bucket has a new etag and count

#### Scenario: Another member's state does not show

- **WHEN** another member favourites an asset in the caller's timeline
- **THEN** the caller's bucket etags are unchanged

#### Scenario: Invalid view

- **WHEN** a client requests `view=deleted`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Hidden view needs recent sign-in

- **WHEN** a member whose last authentication is older than `hidden_reauth` requests `view=hidden`
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required`

#### Scenario: Link principals have no timeline

- **WHEN** a share-link principal requests the bucket list
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: REST and MCP agree

- **WHEN** a member calls `photos_timeline` and `GET /api/photos/v1/timeline/buckets` with the same view
- **THEN** both return the same buckets, counts and etags

### Requirement: Bucket contents for fast scrolling

`GET /api/photos/v1/timeline/buckets/{key}` and `photos_timeline_bucket` SHALL return all visible assets of that month in the view, ordered by local capture time descending then id, as compact items with id, local capture time, displayed width and height, kind, duration for videos, the caller's favourite flag, ThumbHash and the thumbnail version, with `ETag` equal to the bucket's etag and `304` on a match.

#### Scenario: Load one month

- **WHEN** a client requests bucket `2026-07` holding 1 200 visible assets
- **THEN** the response has 1 200 items in order, each with `w`, `h` and `thumbhash`

#### Scenario: Rotated photo keeps its display size

- **WHEN** a bucket holds a photo with EXIF orientation 6 whose displayed size is 3024 × 4032
- **THEN** its item has `w` 3024 and `h` 4032, the same as the asset read reports, with no second turn applied

#### Scenario: Bucket unchanged

- **WHEN** the client sends `If-None-Match` with the bucket's etag
- **THEN** the response is 304

#### Scenario: Malformed key

- **WHEN** a client requests bucket `2026-13`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Empty or invisible month

- **WHEN** a client requests a month with no visible assets
- **THEN** the response is 200 with no items, revealing nothing about other members' assets

#### Scenario: REST and MCP agree

- **WHEN** a member calls `photos_timeline_bucket` with key `2026-07`
- **THEN** the items equal the REST response for the same key

### Requirement: Library size limit is explicit

When a principal's visible library exceeds `max_library_set` assets, timeline, listing and map requests SHALL fail with 503 and problem type `urn:stube:problem:photos:library-too-large` instead of degrading silently.

#### Scenario: Over the limit

- **WHEN** an instance sets `max_library_set = 1000` and a member can see 1 500 assets
- **THEN** `GET /api/photos/v1/timeline/buckets` answers 503 with problem type `urn:stube:problem:photos:library-too-large`
