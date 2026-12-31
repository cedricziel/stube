# Spec Delta: files-tree

## Purpose

Gives every household member a private home space and household-wide shared spaces holding folders and files, with listing, stat, folder creation, rename, move and copy over REST and MCP, all checked by the core's authorization.

## ADDED Requirements

### Requirement: Home spaces

Every `User` or `Agent` principal of a household member SHALL have exactly one home space per household, created on first use by `GET /api/files/v1/spaces`, the WebDAV root or `files_list_spaces`, whose root folder is owned by that account and visible to no one else unless shared. `Link` and `Service` principals SHALL get no home space.

#### Scenario: First listing creates the home

- **WHEN** a member who never used Files calls `GET /api/files/v1/spaces`
- **THEN** the response lists one space with `kind: "home"`, a `root` folder ID and a `state`, and calling it again returns the same space

#### Scenario: Concurrent first use

- **WHEN** two requests of the same member list spaces at the same time for the first time
- **THEN** exactly one home space exists afterwards

#### Scenario: Another member's home is invisible

- **WHEN** member B calls `GET /api/files/v1/nodes/{id}` with the ID of member A's home root
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Token without a household

- **WHEN** an instance-admin token bound to no household calls `GET /api/files/v1/spaces`
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

### Requirement: Shared spaces

A principal holding `core/household#manage` SHALL be able to create a shared space with `POST /api/files/v1/spaces {name, audience, role}`, where `audience` is `members` or `everyone` and `role` is `editor` or `viewer`, rename it with `PATCH` and delete it with `DELETE` when it has no live content and an empty trash. Shared space names SHALL be unique per household by case-insensitive comparison.

#### Scenario: Admin creates a family space

- **WHEN** a household admin posts `{"name": "Family", "audience": "members", "role": "editor"}`
- **THEN** the response is 201 with the space, and every owner, admin and member can upload into its root while guests cannot see it

#### Scenario: Member cannot create a shared space

- **WHEN** a household `member` posts the same body
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no space exists

#### Scenario: Duplicate space name

- **WHEN** an admin creates a shared space named `family` while `Family` exists
- **THEN** the response is 409 with problem type `urn:stube:problem:files:name-conflict`

#### Scenario: Deleting a non-empty space

- **WHEN** an admin deletes a shared space whose root holds a folder
- **THEN** the response is 409 with problem type `urn:stube:problem:files:space-not-empty`

#### Scenario: Retried creation

- **WHEN** the admin repeats the creation request with the same `Idempotency-Key`
- **THEN** the stored 201 response is returned and only one space exists

### Requirement: Space listing

`GET /api/files/v1/spaces` SHALL return the caller's home space, every shared space whose root the caller can view, and every handed-over home space the caller can view, each with `id`, `kind`, `name`, `root`, `state` and `can_edit`, which says whether the caller holds `edit` on the root. `files_list_spaces` SHALL return the same items.

#### Scenario: Guest sees only spaces open to everyone

- **WHEN** a household guest lists spaces in a household with a `members` space and an `everyone` space
- **THEN** the response contains the guest's home and the `everyone` space only

#### Scenario: Viewer of a shared space

- **WHEN** a member lists spaces in a household whose `everyone` space gives the role `viewer`
- **THEN** `can_edit` is false for that space and true for the member's home

#### Scenario: REST and MCP agree

- **WHEN** the same member calls `GET /api/files/v1/spaces` and the MCP tool `files_list_spaces`
- **THEN** both return the same spaces with the same fields

### Requirement: Names are validated

Names SHALL be normalized to NFC and SHALL be 1–255 bytes of UTF-8 without `/`, `\`, NUL or control characters, not `.` or `..`, and without leading or trailing whitespace; an invalid name SHALL be refused with 400 and problem type `urn:stube:problem:validation`.

#### Scenario: Invalid name

- **WHEN** a member creates a folder named `a/b`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to `/name`

#### Scenario: Decomposed input is stored composed

- **WHEN** a member creates a folder whose name is `Café` with a combining accent (NFD)
- **THEN** the folder's name is stored and returned in NFC, and creating the NFC spelling in the same parent collides

### Requirement: Names are unique per folder

Live managed siblings SHALL be unique by NFC case-folded name. A colliding create, copy, move or restore SHALL follow `on_conflict`: `fail` (default for create, copy and move) answers 409 with problem type `urn:stube:problem:files:name-conflict` and extension `existing`; `rename` appends ` (n)` before the extension with the smallest free n; `replace` (file creation only) replaces the existing file's content.

#### Scenario: Case-insensitive collision

- **WHEN** a folder contains `Report.pdf` and a member creates `report.PDF` in it with `on_conflict: "fail"`
- **THEN** the response is 409 with problem type `urn:stube:problem:files:name-conflict` and `existing` is the global ID of `Report.pdf`

#### Scenario: Automatic rename

- **WHEN** a folder contains `IMG_1.jpg` and `IMG_1 (1).jpg` and a file `IMG_1.jpg` is created with `on_conflict: "rename"`
- **THEN** the new file is named `IMG_1 (2).jpg`

### Requirement: Folder listing

`GET /api/files/v1/folders/{id}/children` SHALL return the live children the caller can view (folders first, then files), sorted by `sort` (`name`, `modified`, `size`) and `order`, paginated with sealed cursors (default 50, at most 200), with the space's current `state`. Items SHALL carry `id`, `kind`, `name`, `size`, `media_type`, `modified_at`, `modified_by`, `version`, `origin`, `blake3` and `available`. `files_list` SHALL return the same items.

#### Scenario: Paging through a large folder

- **WHEN** a member lists a folder with 120 files with `limit=50` and follows `next_cursor` twice
- **THEN** the three pages together contain each child exactly once in the requested order

#### Scenario: Cursor from another caller

- **WHEN** member B uses a cursor that was issued to member A
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Listing a folder without view

- **WHEN** a member lists a folder in another member's home
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Listing a file

- **WHEN** a member calls the children endpoint with the ID of a file they can view
- **THEN** the response is 409 with problem type `urn:stube:problem:files:not-a-folder`

#### Scenario: Children of a trashed folder

- **WHEN** a member lists a folder whose parent is in the trash
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: REST and MCP agree on listings

- **WHEN** the same member lists the same folder with `GET …/children?sort=modified` and with `files_list {"folder": …, "sort": "modified"}`
- **THEN** both return the same items in the same order

### Requirement: Stat and breadcrumbs

`GET /api/files/v1/nodes/{id}` SHALL return one node with a strong `ETag` derived from its version and honour `If-None-Match`. `POST /api/files/v1/nodes/stat` SHALL accept up to 100 IDs and return the visible ones in `items` and every other ID in `not_found`, without distinguishing missing from invisible. `GET /api/files/v1/nodes/{id}/path` SHALL return the node's ancestors from the highest one the caller can view. `files_stat` SHALL return the same data including the path.

#### Scenario: Conditional stat

- **WHEN** a client repeats `GET /nodes/{id}` with `If-None-Match` equal to the ETag it received and nothing changed
- **THEN** the response is 304 without a body

#### Scenario: Batch stat hides invisible nodes

- **WHEN** a member posts 3 IDs, one of their own file, one of another member's private file and one that never existed
- **THEN** `items` holds the first and `not_found` holds the other two in no distinguishable way

#### Scenario: Stat hides an invisible parent

- **WHEN** member B, to whom folder `A/Trips/2026` was shared, stats `2026`
- **THEN** `parent` is null, and B's stat of files inside `2026` names `2026` as their parent

#### Scenario: Breadcrumbs of a shared folder

- **WHEN** member B, to whom folder `A/Trips/2026` in member A's home was shared, requests its path
- **THEN** the path starts at `2026` and contains no ancestor B cannot view

#### Scenario: Stat over MCP

- **WHEN** the same member calls `GET /nodes/{id}` plus `GET /nodes/{id}/path` and the MCP tool `files_stat {"id": …}`
- **THEN** the MCP result equals the node and its path from the two REST calls

#### Scenario: Batch too large

- **WHEN** a client posts 101 IDs to `/nodes/stat`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Which nodes still exist

`POST /api/files/v1/nodes/exists` SHALL accept up to 100 file and folder IDs and list each, as sent, in `exists` or `gone`. A node is in `exists` when it is there, live or in the trash, is not being permanently deleted, and the caller may view it. Having created a node grants nothing. Every other ID, one naming the other kind included, is in `gone`, which does not tell a node that never was from one the caller may not see. It is client sync support and has no MCP tool.

#### Scenario: Own upload moved out of sight

- **WHEN** a member asks about a file they uploaded that now sits where they cannot view it
- **THEN** it is in `gone`, like another member's private file

#### Scenario: Trash and permanent delete

- **WHEN** a member asks about a file in a trashed folder and about one being permanently deleted
- **THEN** the first is in `exists` and the second in `gone`

#### Scenario: Another household

- **WHEN** a member of another household asks about the same IDs
- **THEN** all are in `gone`

#### Scenario: Not a Files node

- **WHEN** one ID is malformed or of another module, or there are 101 IDs
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and no list

### Requirement: Create folders

`POST /api/files/v1/folders {parent, name}` SHALL create a folder when the caller holds `edit` on the parent, and `{space, path, ensure: true}` SHALL create every missing folder of a `/`-separated path below the space root (like `mkdir -p`) and return the last one, reusing existing folders. `files_create_folder` SHALL behave the same.

#### Scenario: Guard a fresh private creation

- **WHEN** a caller sets `private_home_only: true` on POST /folders and files_create_folder
- **THEN** creation requires a fresh name in their own Home with only that account able to view the parent through direct, inherited, group or link access, serialized with authorization changes until commit
- **AND** a shared destination returns 403 `urn:stube:problem:forbidden` without creating anything and an identical retry of a successful keyed request replays the original item

#### Scenario: Create a folder

- **WHEN** a member creates `Taxes` in their home root
- **THEN** the response is 201 with the folder, its `parent` and `version: 1`

#### Scenario: Ensure a backup path

- **WHEN** the Photos app posts `{"space": "home", "path": "Photos/Pixel 9", "ensure": true}` and `Photos` already exists
- **THEN** the response is 200 with the existing-or-new `Pixel 9` folder inside the existing `Photos` folder

#### Scenario: Viewer cannot create

- **WHEN** a member who holds only `viewer` on a folder creates a subfolder in it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Too deep

- **WHEN** a folder would be created at depth 33 below its space root
- **THEN** the response is 409 with problem type `urn:stube:problem:files:too-deep`

#### Scenario: Retried creation

- **WHEN** the client repeats `POST /folders` with the same `Idempotency-Key` and body
- **THEN** it receives the stored 201 response and only one folder exists

#### Scenario: Retried creation with another body

- **WHEN** the client reuses the `Idempotency-Key` with a different name
- **THEN** the response is 422 with problem type `urn:stube:problem:idempotency-key-reused`

#### Scenario: REST and MCP create the same folder

- **WHEN** the same member creates `Notes` with `POST /folders` in one folder and with `files_create_folder` in an identical second folder
- **THEN** both results have the same fields apart from `id`, `parent` and timestamps

### Requirement: Rename and move

`PATCH /api/files/v1/nodes/{id} {name?, parent?, on_conflict?}` SHALL rename and/or move a node when the caller holds `delete` on the node and `edit` on the destination, honouring `If-Match`. A move SHALL change only the moved node; descendants move with it. Space roots SHALL NOT be moved or renamed, and a root the caller cannot see SHALL answer `not-found` rather than `forbidden`. `files_move` SHALL behave the same.

#### Scenario: Rename a file

- **WHEN** a member renames `draft.txt` to `final.txt` with `If-Match` equal to its current ETag
- **THEN** the response is 200 with the new name and a higher `version`

#### Scenario: Stale ETag

- **WHEN** another client renamed the file first and this client sends the old ETag
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed`

#### Scenario: Move a large folder

- **WHEN** a member moves a folder holding 50 000 descendants into another folder
- **THEN** the response arrives without touching the descendants' rows, and every descendant's path reflects the new location

#### Scenario: Move into a folder without edit

- **WHEN** a member moves their file into a shared folder where they are only a viewer
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the file stays where it was

#### Scenario: Retried move

- **WHEN** the client repeats the move with the same `Idempotency-Key`
- **THEN** the stored response is returned and the node moved once

#### Scenario: REST and MCP move alike

- **WHEN** the same member moves one file with `PATCH /nodes/{id}` and an identical second file with `files_move`
- **THEN** both results show the new parent and name with the same fields apart from `id` and timestamps

### Requirement: Folder moves stay within one space

A file MAY move across the household's spaces. A folder whose descendants would keep their stored `space_id` SHALL NOT: such a move SHALL fail with 409 and problem type `urn:stube:problem:files:cross-space-move` until the effective space is derived from the ancestor chain.

#### Scenario: Cross-space folder move

- **WHEN** a member moves a folder into a folder of another space
- **THEN** the response is 409 with problem type `urn:stube:problem:files:cross-space-move` and the folder stays where it was

### Requirement: Moves cannot create cycles

Moving a node into itself or one of its descendants SHALL fail with 409 and problem type `urn:stube:problem:files:cycle`, also when two concurrent moves would together create a cycle.

#### Scenario: Cycle

- **WHEN** a member moves folder `A` into `A/B`
- **THEN** the response is 409 with problem type `urn:stube:problem:files:cycle`

#### Scenario: Concurrent opposite moves

- **WHEN** one request moves `A` into `B` while another moves `B` into `A`
- **THEN** exactly one succeeds and the other fails with problem type `urn:stube:problem:files:cycle`

### Requirement: Copy

`POST /api/files/v1/nodes/{id}/copy {parent, name?, on_conflict?}` SHALL copy a managed file or folder the caller can view into a folder where it holds `edit`. Managed file copies SHALL share the source blob without reading or writing blob bytes. Copies SHALL NOT carry the source's shares. `files_copy` SHALL behave the same. External-file copies are specified under External mounts and use the safe opener.

#### Scenario: Copy a file

- **WHEN** a member copies a 1 GiB managed file into another folder
- **THEN** the response is 201 with a new file ID and no additional bytes are written to blob storage

#### Scenario: Copy without view on the source

- **WHEN** a member copies a file from another member's private home
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Shares are not copied

- **WHEN** a member copies a folder that is shared with account C
- **THEN** C cannot view the copy unless C can view its new parent

#### Scenario: Retried copy

- **WHEN** the client repeats the copy with the same `Idempotency-Key`
- **THEN** the stored response is returned and only one copy exists

#### Scenario: REST and MCP copy alike

- **WHEN** the same member copies one file with REST and the same file with `files_copy` into two folders
- **THEN** both copies have the same name, size and media type and share the source's blob

### Requirement: Folder copies with external descendants

A folder copy with an external descendant SHALL run as a job, however small it is, and read each external file through the safe opener into a managed blob. A file that cannot be read or does not fit SHALL be left out, and the finished copy SHALL name it in a text file `_stube-skipped.txt`. Before a batch reads a file, the job SHALL check that the requester still may view it. A share link SHALL copy no external file.

#### Scenario: Folder copy with a file that is gone

- **WHEN** a member copies a folder holding an attached mount, and one of its files is replaced by a link before the job reads it
- **THEN** the copy holds the other files as managed files, nothing outside the mount is read, and `_stube-skipped.txt` names the missing file

#### Scenario: Access lost before the files are read

- **WHEN** the requester loses access to the mount after the copy was accepted
- **THEN** the job stops and reads no file

### Requirement: No room for the list of left out files

When the store has no room for `_stube-skipped.txt` either, the job SHALL end without the list and keep what it copied. The log SHALL hold the number of left out files and none of their names.

#### Scenario: Full store

- **WHEN** a file is left out because the store is full, and the list of left out files does not fit either
- **THEN** the job ends, the other files stay in the copy, and the log holds no file name

### Requirement: Large folder copies run as jobs

A folder copy of at most 500 nodes SHALL complete in the request with 201; a larger one SHALL create the top folder at once and answer 202 with the folder and a job that copies the rest in batches of at most 500 nodes per transaction.

#### Scenario: Large folder copy

- **WHEN** a member copies a folder holding 2 000 files
- **THEN** the response is 202 with the new folder and a job ID, and when the job is done the new folder holds 2 000 files

#### Scenario: Authorization of a queued batch

- **WHEN** a queued copy resumes after the source tree or sharing changes
- **THEN** it copies only live managed descendants recorded and authorized in the acceptance transaction
- **AND** the requesting household member must still have view on the source root and copied objects and edit on the destination root and actual destination parents for the batch to commit
- **AND** loss of access stops the job and preserves its previously committed batches

#### Scenario: Legacy queued copy

- **WHEN** a worker receives an old payload lacking the requesting account and accepted source scope
- **THEN** the job fails permanently before copying any more nodes

### Requirement: Skip identical uploads

File creation SHALL accept `on_conflict: "skip_if_same"`: when the colliding sibling is a managed file with the same BLAKE3 hash as the new content, the server SHALL answer 200 with that file and change nothing; otherwise it SHALL answer as `fail` does.

#### Scenario: Backup retry of the same photo

- **WHEN** the Photos app posts `IMG_1.jpg` with `on_conflict: "skip_if_same"` and the folder already holds `IMG_1.jpg` with the same hash
- **THEN** the response is 200 with the existing file, no event is published and no file is added

#### Scenario: Same name, different content

- **WHEN** the existing `IMG_1.jpg` has a different hash
- **THEN** the response is 409 with problem type `urn:stube:problem:files:name-conflict` and `existing` set

#### Scenario: Skip into a folder without edit

- **WHEN** a viewer of the folder posts with `skip_if_same`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`, whether or not an identical file exists

#### Scenario: Retried skip

- **WHEN** the client repeats the request with the same `Idempotency-Key`
- **THEN** the stored 200 is returned
