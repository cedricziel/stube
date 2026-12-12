# Spec Delta

## Purpose

Gives every household a timeline of what happened to its objects, recorded by modules as ActivityStreams 2.0 activities and shown to each member only as far as they may see the objects involved.

## ADDED Requirements

### Requirement: Modules record activities in the producing transaction

A module that declares the `activity` capability SHALL be able to record an activity inside the transaction that performs the change. The activity is stored only if that transaction commits.

#### Scenario: Committed change has an activity

- **WHEN** the Files module creates a file and records a `Create` activity in the same transaction, which commits
- **THEN** members who may view the file see that activity in the household feed

#### Scenario: Rolled-back change has none

- **WHEN** the transaction that recorded the activity rolls back
- **THEN** no feed ever contains that activity

#### Scenario: Undeclared capability

- **WHEN** a module whose manifest does not declare `activity` records an activity
- **THEN** recording fails with a capability error

### Requirement: Activities use the ActivityStreams 2.0 vocabulary

An activity SHALL have `type` Create, Update, Delete, Add, Remove or Move; an `actor` global ID; an `object` global ID owned by the recording module; `target` for Add and Move; `origin` for Remove and Move and optionally for Delete; and `published`, clamped to the commit time. Activities missing a required property SHALL be rejected.

#### Scenario: Unsupported type rejected

- **WHEN** a module records an activity with type `Join`
- **THEN** recording fails with an invalid-activity error and the module's transaction can still commit without it

#### Scenario: Move without origin rejected

- **WHEN** a module records a `Move` with a `target` but no `origin`
- **THEN** recording fails with an invalid-activity error

#### Scenario: Foreign object rejected

- **WHEN** module `photos` records an activity whose object is `stube:files:file:<uuid>`
- **THEN** recording fails with an invalid-activity error

#### Scenario: Future timestamp clamped

- **WHEN** a module records an activity with `published` one year in the future
- **THEN** the stored `published` equals the commit time

### Requirement: Activity visibility follows the objects it names

An activity SHALL be visible to a caller only if the caller has `view` on its `object` and on its `target` and `origin` when present. A `Delete` SHALL instead require `view` on its `origin` (and on its `target` when present) and is invisible without an origin, however visible its target.

#### Scenario: Add to private album hidden

- **WHEN** Alice adds a photo Bob may view to an album Bob may not view
- **THEN** the `Add` activity is not in Bob's feed

#### Scenario: Delete without origin

- **WHEN** a `Delete` has a `target` the caller may view but no `origin`
- **THEN** the feed does not contain it

#### Scenario: Delete visible through origin

- **WHEN** Files records `Delete` of a file with `origin` its folder and the file is destroyed
- **THEN** members who may view the folder see the `Delete`, with the object shown as a `Tombstone`

#### Scenario: Moved object follows its new place

- **WHEN** a file is moved from a shared folder into Alice's private folder
- **THEN** members without access to the file no longer see any activity whose object is that file

### Requirement: Deleting an object removes its earlier activities

When an event `dev.stube.<module>.<type>.deleted` is delivered for an object, the core SHALL delete that object's activities except `Delete` activities.

#### Scenario: History of a deleted file

- **WHEN** a file with `Create` and `Update` activities is deleted and its delete event is processed
- **THEN** only its `Delete` activity remains

### Requirement: Recording an activity emits an event

Each stored activity SHALL produce a CloudEvent `dev.stube.core.activity.created`, written in the same transaction, with `subject` the activity's object global ID and `data` the stored activity as ActivityStreams JSON with IDs only.

#### Scenario: Event carries the activity

- **WHEN** an activity is recorded and its transaction commits
- **THEN** subscribers receive one `dev.stube.core.activity.created` event whose `data.id` equals the activity's ID

### Requirement: The household feed is an OrderedCollectionPage

`GET /api/v1/activity` SHALL return an ActivityStreams 2.0 `OrderedCollectionPage` (`@context`, `type`, `id`, `partOf`, `orderedItems` newest first, `next` when more exist) plus the opaque `next_cursor`. It requires an authenticated principal with a household.

#### Scenario: Feed lists recent activity

- **WHEN** an authenticated member requests `GET /api/v1/activity`
- **THEN** the response is 200 with an `OrderedCollectionPage` whose `orderedItems` are visible activities ordered by `published` descending

#### Scenario: Unauthenticated

- **WHEN** the request has no valid access token
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: Feed entries are rendered from current summaries

Objects, targets and origins SHALL be rendered from their modules' object resolvers at read time, and actors from the core account resolver; nothing user-named is stored with the activity. An actor no longer in the household SHALL be rendered with its ID only.

#### Scenario: Renamed object

- **WHEN** a file is renamed after its `Create` activity was recorded
- **THEN** the feed shows the `Create` with the file's current name

#### Scenario: Former member as actor

- **WHEN** the actor of an activity has left the household
- **THEN** the activity shows the actor as `{"type":"Person","id":"stube:core:account:<uuid>"}` without a name

### Requirement: Feed items are filtered by authorization and scopes

The feed SHALL contain only visible activities, only of modules for which the token holds `<module>:read` and that are enabled for the household, and requires `core:read`. Hidden activities SHALL NOT affect returned items, aggregates or counts. When a bounded scan finds older candidates, an encrypted opaque continuation MAY advance past hidden rows; its presence signals only that more candidates exist and MUST NOT disclose a hidden row's identifier or timestamp.

#### Scenario: Private activity hidden

- **WHEN** Alice uploads a private file and Bob, a member without access, reads the feed
- **THEN** Bob's feed does not contain the upload and no aggregate counts it

#### Scenario: Other household isolated

- **WHEN** a member of another household reads their feed
- **THEN** it never contains activities from Alice's household

#### Scenario: Scope narrows feed

- **WHEN** an agent token with `core:read photos:read` reads the feed
- **THEN** only Photos activities are returned

#### Scenario: Missing core:read

- **WHEN** a token without `core:read` requests the feed
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Disabled module

- **WHEN** Photos is disabled for the household
- **THEN** the feed contains no Photos activities until it is re-enabled

#### Scenario: Hidden capped scan continues to older visible activity

- **WHEN** a capped scan encounters 20,000 hidden activities and an older visible activity exists beyond the scan boundary
- **THEN** the empty page has an encrypted opaque `next_cursor` and a `next` link, neither exposes hidden row identifiers or timestamps, and following the cursor reaches the older visible activity

#### Scenario: Exhausted hidden scan has no continuation

- **WHEN** a scan encounters exactly 20,000 hidden activities and no older candidate exists
- **THEN** the empty page has no `next` link and `next_cursor` is null

The continuation's presence indicates that additional candidates exist, even if the current page contains no visible activities.

#### Scenario: Burst spanning the scan boundary

- **WHEN** a burst's visible activities fall on both sides of the 20,000-candidate scan boundary and each is within the aggregation windows of its neighbour
- **THEN** no page shows the burst partially: the page withholds it, the cursor carries its activities' IDs forward past the scanned rows, the continuation reloads and reauthorizes them against current scopes, enablement and tuples, and a later page shows one aggregate

#### Scenario: Burst starting the scan or spanning several scans

- **WHEN** the newest visible activity of a burst is the first scanned row, or the burst's activities fall in three or more consecutive 20,000-candidate scans
- **THEN** every page withholds the burst, each request authorizes at most 20,000 candidates including the carried activities, and the page that closes the burst shows it once, whole

#### Scenario: Revocation strips withheld members

- **WHEN** the caller loses `view` on some activities of a withheld burst before the continuation
- **THEN** the continuation counts and shows only the activities that are still visible

#### Scenario: Timeline gap closes a trailing group

- **WHEN** the next candidate beyond the scan boundary is more than 10 minutes older than the last visible activity of the trailing group, or the group already has 1,000 activities
- **THEN** the group is shown on the current page without waiting for older candidates

### Requirement: Per-object feed

`GET /api/v1/activity?object=<global ID>` SHALL return the visible activities whose `object`, `target` or `origin` is that global ID. If the caller may not view the object, the response SHALL be 404, the same as for an object that does not exist.

#### Scenario: Album history

- **WHEN** a member with access requests the feed for an album
- **THEN** it contains visible activities on the album and visible activities that added photos to it

#### Scenario: Object not visible

- **WHEN** Bob requests the feed for Alice's private album
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Malformed object

- **WHEN** the `object` parameter is not a global ID
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Bursts are aggregated

Consecutive visible activities SHALL merge into one entry when they share actor, type (Create, Add, Update, Remove or Delete), object type, target and origin, each lies within 10 minutes of its neighbour, and the group spans at most 60 minutes and 1000 activities. An aggregate has its own ID and an `object` of type `Collection` with `totalItems` and up to 10 `items`.

#### Scenario: Forty photos added

- **WHEN** Alice adds 40 photos to an album within 5 minutes and Bob may view all of them and the album
- **THEN** Bob sees one `Add` entry whose object has `totalItems` 40, `published` the newest and `startTime` the oldest activity time, and whose `id` differs from every member activity's ID

#### Scenario: Partially visible burst

- **WHEN** Bob may view only 10 of the 40 photos
- **THEN** Bob's aggregate shows `totalItems` 10

#### Scenario: Delete burst

- **WHEN** Alice deletes several files from a folder within 5 minutes and Bob may view the folder
- **THEN** Bob sees one `Delete` entry whose object is a `Collection` with `totalItems` and up to 10 `items`, each a `Tombstone` with only `type` and `id`; the deleted objects are never resolved, so an unreadable or unavailable deleted object cannot change or fail the entry

#### Scenario: Gap splits burst

- **WHEN** two `Add` activities by the same actor to the same album are 15 minutes apart
- **THEN** they appear as separate entries

### Requirement: Feed paginates with sealed cursors

The feed SHALL use `limit` (default 20, max 100) and sealed cursors bound to the caller, household, endpoint and the `object` filter (never `limit`). A cursor encodes either the position of the last shown aggregate or the scan frontier, which may sit at an activity hidden from the caller, plus the IDs of a withheld burst's visible activities, which the next request reauthorizes. A cursor never discloses the ID or timestamp of a hidden activity. An aggregate never repeats on a later page.

#### Scenario: Following the cursor

- **WHEN** a client follows `next` while new activities are being recorded
- **THEN** it receives older activities only, none repeated

#### Scenario: Cursor with other parameters

- **WHEN** a cursor from a household feed is sent with `object=<gid>`
- **THEN** the response is 400 with problem type `urn:stube:problem:search:invalid-cursor`

#### Scenario: Cursor of another user

- **WHEN** Bob sends a feed cursor issued to Alice
- **THEN** the response is 400 with problem type `urn:stube:problem:search:invalid-cursor`

### Requirement: MCP tool core_activity returns the same feed as REST

The core SHALL register MCP tool `core_activity` (scope `core:read`) accepting `object`, `limit` and `cursor`, clamping `limit` to 1 to 100 exactly as REST does instead of rejecting a larger value, returning the REST body as structured content, annotated read-only, non-destructive, idempotent and closed-world, with rendered names marked as untrusted content.

#### Scenario: Parity for the same user

- **WHEN** the same user reads the feed over REST and through `core_activity` with equal scopes
- **THEN** both return identical entries in identical order

#### Scenario: Denied over MCP

- **WHEN** Bob calls `core_activity` with `object` set to Alice's private album
- **THEN** the tool returns an error result with problem type `urn:stube:problem:not-found` and status 404

### Requirement: Activities expire after the retention period

The core SHALL delete activities whose `published` is older than `[search] activity_retention_days` (default 365, minimum 30) by a daily job.

#### Scenario: Old activity purged

- **WHEN** an activity is 366 days old under the default retention and the purge job runs
- **THEN** no feed contains it anymore

#### Scenario: Retention below minimum

- **WHEN** the configuration sets `[search] activity_retention_days = 7`
- **THEN** the server refuses to start with a configuration error naming `search.activity_retention_days`

### Requirement: Household and module purges remove activities

The core SHALL delete all activities of a household when `dev.stube.core.household.deleted` is delivered, and all activities of a module in a household when `dev.stube.core.module.purged` is delivered.

#### Scenario: Deleted household purged

- **WHEN** a household is deleted and its deletion event is processed
- **THEN** no activity of that household remains stored

#### Scenario: Module data purged

- **WHEN** the household purges the Photos module's data
- **THEN** no Photos activity of that household remains stored
