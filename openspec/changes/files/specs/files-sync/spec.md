# Spec Delta: files-sync

## Purpose

Lets clients keep a local copy of a space current with JMAP-style `/changes`, and lets other modules (Photos, Music) and clients follow every file change through CloudEvents, including a snapshot of files that existed before they subscribed.

## ADDED Requirements

### Requirement: Per-space changes

`GET /api/files/v1/spaces/{space_id}/changes?since=&max_changes=` SHALL return `{created, updated, destroyed, new_state, has_more}` of node global IDs for the space to callers holding `view` on the space root, through the gateway's changes service, and folder listings SHALL return the space's current `state`.

#### Scenario: Incremental sync of a space

- **WHEN** a client holding state S of its home calls `/changes?since=S` after a file was uploaded and a folder renamed
- **THEN** `created` holds the file, `updated` holds the folder and `has_more` is false

#### Scenario: Changes of a space without view

- **WHEN** a member calls the changes endpoint of another member's home
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: State from before a share

- **WHEN** a folder was shared with the caller after it obtained state S
- **THEN** `/changes?since=S` answers 410 with problem type `urn:stube:problem:cannot-calculate-changes`, and the client re-lists

#### Scenario: Large copy stays within max_changes

- **WHEN** a 2 000-file folder copy completes and a client calls `/changes?since=S&max_changes=500`
- **THEN** the response has at most 500 IDs and `has_more: true`, and no 410 is returned because of the copy

### Requirement: Change classification

Creating or restoring a node, or moving it into the space, SHALL count as `created`; renaming, moving within the space or changing content as `updated`; trashing, deleting permanently or moving out of the space as `destroyed`. Only the node an operation acts on SHALL be recorded, not its descendants, and a client that learns of a folder it does not hold SHALL list it.

#### Scenario: Move between spaces

- **WHEN** a file moves from the home space into the `Family` space
- **THEN** home's changes list it in `destroyed` and Family's changes list it in `created`

#### Scenario: Trashing a big folder is one change

- **WHEN** a folder with 10 000 descendants is trashed
- **THEN** the space's changes since the previous state list exactly that folder in `destroyed`

### Requirement: Destroyed entries reach clients that saw the node

The space changes SHALL report a trashed node, or a node moved to another space, in `destroyed` to every caller who can view the space root, and SHALL report a permanently deleted node in `destroyed` only to callers who could view it when it was deleted; `created` and `updated` entries SHALL be limited to nodes the caller can view now.

#### Scenario: Trashed file reaches a member of a shared space

- **WHEN** member A trashes a file in the `Family` space and member B, who can view the space, syncs
- **THEN** B's changes list the file in `destroyed`

#### Scenario: File moved to a private home

- **WHEN** member A moves a file from `Family` into A's private home and member B syncs `Family`
- **THEN** B's changes list the file in `destroyed`, and B cannot stat it

#### Scenario: Deleted file B never saw

- **WHEN** a file in a folder of A's home that was never shared with B is deleted permanently and B syncs a space B can view
- **THEN** no change mentions that file

### Requirement: File and folder events

Files SHALL publish, in the transaction of each change, `dev.stube.files.file.{created,updated,moved,trashed,restored,deleted}` and the same verbs for `folder`, with the node's global ID as `subject`, the row version as `subjectversion` and the space collection with its new state. Events SHALL NOT be client-visible: clients learn of changes through `StateChange` and `/changes`, never from event data, which holds full paths for server-side subscribers.

#### Scenario: File deleted during a subtree sync

- **WHEN** a trashed file is deleted permanently while the sync of its folder has already read it
- **THEN** the sync publishes no event for the file, so `deleted` stays its last event

#### Scenario: Upload emits created

- **WHEN** a member creates a file from an upload
- **THEN** exactly one `dev.stube.files.file.created` is committed with the file's BLAKE3 hash and `origin: "managed"`

#### Scenario: Rolled-back change emits nothing

- **WHEN** a move fails after its row update because the destination name is taken
- **THEN** no `moved` event is published

#### Scenario: Client stream carries no file events

- **WHEN** member B, to whom folder `A/Trips/2026` was shared, opens the event stream with `types=dev.stube.files.file.*` and A uploads into `2026`
- **THEN** B receives a `StateChange` for the space collection and no CloudEvent, so B never sees the path `Trips/2026`

### Requirement: File event data

File event data SHALL contain at least `id`, `space`, `parent`, `name`, `path`, `media_type`, `size`, `modified_at`, `origin`, `blake3` (null for external files), `mount`, `content_version` and `live`. A rename and a move SHALL also carry `old_path`, and a move `old_parent`.

#### Scenario: External file event

- **WHEN** a scan finds a new file on an external mount
- **THEN** its `dev.stube.files.file.created` data has `origin: "external"`, `blake3: null` and the mount's global ID in `mount`

#### Scenario: File renamed or moved

- **WHEN** `Trips/a.jpg` is renamed to `b.jpg` and then moved to the folder `Kept`
- **THEN** the `updated` event carries `old_path: "Trips/a.jpg"`, and the `moved` event `old_path: "Trips/b.jpg"` and the former folder in `old_parent`

### Requirement: Deletion events for every file

When a folder is deleted permanently, its mount is detached or a scan finds it gone, Files SHALL publish `deleted` for every file below it before `deleted` for the folder, so that a subscriber removes what it derived by file ID and not by path.

#### Scenario: Trashed folder deleted for good

- **WHEN** a trashed folder with two files is deleted permanently
- **THEN** each file gets a `dev.stube.files.file.deleted` event before the folder's `dev.stube.files.folder.deleted`

### Requirement: Subtree events after trash and restore

Trashing or restoring a folder SHALL be followed by `trashed` or `restored` events for every file below it, published in batches by a job according to each file's current state.

#### Scenario: Files below a trashed folder

- **WHEN** a folder holding 1 200 photos is trashed
- **THEN** within the job's run each photo gets a `dev.stube.files.file.trashed` event with `live: false`

#### Scenario: Trash then quick restore converges

- **WHEN** a folder is trashed and restored before its subtree job ran
- **THEN** the files below it end with `restored` events with `live: true`, and none is left trashed for subscribers

#### Scenario: Restore still open while the job runs

- **WHEN** a folder's restore, or the trash or restore of a folder above it or a file below it, is not committed yet when the subtree job starts
- **THEN** the job waits for it, and the last event of each file says whether the file is live

#### Scenario: Permanent delete while the job runs

- **WHEN** a trashed folder is deleted permanently while its subtree job runs
- **THEN** no event of a file has a higher version than its `deleted` event

### Requirement: Snapshot source for files

Files SHALL contribute a `SnapshotSource` for `dev.stube.files.file` that pages every live file of the household, managed and external, in a stable order, with record data equal to the `created` event data, so subscribers declaring `backfill: true` receive existing files before live events. Trashed files SHALL NOT appear in snapshots.

#### Scenario: Photos enabled after files exist

- **WHEN** a household with 5 000 images in Files enables Photos, whose subscriber declares `backfill: true`
- **THEN** Photos receives 5 000 `dev.stube.files.file.snapshot` records followed by live events

#### Scenario: Snapshot excludes trash

- **WHEN** one of those images is in the trash during the backfill
- **THEN** no snapshot record is delivered for it

#### Scenario: Snapshot stays in the household

- **WHEN** backfill runs for household H1
- **THEN** no record of household H2 is delivered

### Requirement: The old place stays on the server

`old_path` and `old_parent` SHALL reach server-side subscribers only. Anything that later sends event data to a client SHALL leave them out unless that client may view the old place.

#### Scenario: Move from a private home to a shared space

- **WHEN** member A moves a file from a folder of A's private home to a space member B can view
- **THEN** nothing B's client receives names the old folder or path

### Requirement: Folder event data

Folder event data SHALL contain `id`, `space`, `parent`, `name`, `path`, `origin`, `mount` and `live`, where `name` and `path` are the values after the change; `moved` events and renames (`updated` with `changed: ["name"]`) SHALL also contain `old_path`, and moves `old_parent`. Descendants SHALL get no event of their own for an ancestor's rename or move; subscribers rewrite stored paths that start with `old_path` followed by `/`.

#### Scenario: Folder moved

- **WHEN** folder `Photos/2026` is moved into `Photos/Pixel 9`
- **THEN** one `dev.stube.files.folder.moved` is published with `old_path: "Photos/2026"`, `path: "Photos/Pixel 9/2026"` and `old_parent` = the former parent's global ID, and no file event is published for the files inside

#### Scenario: Folder renamed

- **WHEN** folder `Trips` is renamed to `Travel`
- **THEN** `dev.stube.files.folder.updated` carries `changed: ["name"]`, `name: "Travel"`, `path` ending in `Travel` and `old_path` ending in `Trips`

#### Scenario: Stored paths corrected once

- **WHEN** a household has files below a folder that was renamed before folder events carried `old_path`
- **THEN** Files publishes `dev.stube.files.file.moved` once for each live file below it, with the current `path`, an empty `changed`, no `old_path` and the version the file already has
- **AND** the file's `ETag`, dates, history and sharing stay the same, and the activity list and the notifications gain no entry

#### Scenario: Trash during the correction

- **WHEN** a file is trashed, moved or deleted while its path is being published
- **THEN** the event of that change is delivered last, and a file that was already in the trash gets no `moved` event

#### Scenario: Older change still open during the correction

- **WHEN** a transaction that began before the correction renames a folder after the correction has started
- **THEN** the correction waits for it and publishes the path after the rename

#### Scenario: Mount scan during the correction

- **WHEN** a mount scan runs while the paths of files on that mount are being published
- **THEN** neither waits for a lock of the other

#### Scenario: Private folder event stays private

- **WHEN** member A moves a folder inside A's private home and member B listens for `dev.stube.files.folder.*`
- **THEN** B receives no event for it
