# Spec Delta: external-mounts

## Purpose

Shows existing directories on the server's disks (a media library, a scanned archive) inside Files without copying them: an instance admin configures mounts, household admins attach them as folders, a scan keeps rows in step with the disk, and other modules index the files exactly like uploaded ones, while nothing outside the configured directory can ever be read and nothing on it is ever written.

## ADDED Requirements

### Requirement: Mount configuration

The instance admin SHALL configure mounts as `[modules.files.external_mounts.<id>]` with an id matching `^[a-z0-9][a-z0-9-]{0,23}$`, `path`, `read_only`, an optional `households` list (household UUIDs or `"*"`, default none), `scan_interval`, `watch` and `one_filesystem`. A configured path that does not exist at startup, or whose disk gives no answer within a bounded time, SHALL only log a warning and make its attachments `unavailable`.

#### Scenario: Missing disk at startup

- **WHEN** the configured path does not exist when the server starts
- **THEN** the server starts, logs a warning and the mount's attachments report `state: "unavailable"`

#### Scenario: Disk without an answer at startup

- **WHEN** the disks of several configured paths do not answer when the server starts
- **THEN** the server starts after one bounded wait for all of them, logs a warning for each, and the admin listing shows them as `unreadable`

### Requirement: Unsafe mount configurations fail startup

Startup SHALL fail before any listener binds when `read_only` is not `true`, the id is invalid, the path is not absolute or not canonical, or the path equals, contains or lies inside the data directory, the blob storage directories, the master key's directory, `/proc`, `/sys` or `/dev`.

#### Scenario: Writable mount refused

- **WHEN** the configuration sets `read_only = false` for mount `media`
- **THEN** startup fails with an error naming `modules.files.external_mounts.media.read_only`

#### Scenario: Mount over the blob store

- **WHEN** a mount's `path` is the parent directory of `blobs.path`
- **THEN** startup fails naming both keys

### Requirement: Attaching a mount

A principal holding `core/household#manage` and `edit` on a folder can list the mounts allowed for the household with `GET /api/files/v1/mounts/available` and attach one with `POST /api/files/v1/mounts {config_id, parent, name}`, which creates a folder representing the mount and starts a scan when its root is present. A mount not allowed for the household SHALL answer 404; a second attachment in the same household SHALL answer 409 with problem type `urn:stube:problem:files:already-attached`.

#### Scenario: Admin attaches the media library

- **WHEN** an admin of a household listed in mount `media`'s `households` attaches it as `Media` in the `Family` space
- **THEN** the response is 201 with the mount in `state: "scanning"`, a folder `Media` appears, and every member who can view `Family` can browse `Media` once the scan has run

#### Scenario: Attach a mount whose path is missing

- **WHEN** an admin attaches a configured mount whose path is not present
- **THEN** the response is 201 with the mount in `state: "unavailable"`, the folder exists, and no scan is queued until the recovery check finds the root

#### Scenario: Mount of another household

- **WHEN** an admin of a household not listed in `households` attaches `media`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Member attaches

- **WHEN** a household member without `manage` posts the attach request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried attach

- **WHEN** the admin repeats the attach request with the same `Idempotency-Key`
- **THEN** the stored 201 is returned and only one attachment exists

### Requirement: Mount administration is for household admins

`GET /mounts`, `GET /mounts/{id}` and `DELETE /mounts/{id}` SHALL list, show (state, last scan, held removals) and detach attachments for the same principals, and no Files response SHALL contain a host path.

#### Scenario: Host path stays hidden

- **WHEN** a member stats the `Media` folder or an admin lists available mounts
- **THEN** no response contains the host path

### Requirement: Reading in the background can be switched off

Each attached mount SHALL have a switch that lets apps read its files in the background. It SHALL be on for new mounts and for mounts attached before the switch existed. Whoever may manage the household's mounts SHALL be able to change it on the Mounts page, over REST and as an MCP tool. The page SHALL name only the apps that read.

#### Scenario: Switched off

- **WHEN** an admin turns the switch off while Music reads songs from the mount
- **THEN** no job opens a further file of the mount, no song counts as failed, what Music found stays, and people still open the files

#### Scenario: Switched on

- **WHEN** an admin turns the switch on again
- **THEN** `mount.updated` is published once with `background_reading: true`, and Music starts to read without waiting for its schedule

#### Scenario: Not allowed

- **WHEN** a member without `manage`, or an admin of another household, changes the switch
- **THEN** the first gets `urn:stube:problem:forbidden`, the second `urn:stube:problem:not-found`, and nothing changes

### Requirement: Scanning

Scans SHALL reconcile rows with the disk: new entries become `files/file` or `files/folder` rows at their relative path (no blob) with `created` events; size, mtime or inode changes yield `updated` events with a higher `content_version`; an inode at a new path yields `moved`, unless the rename's ends are scanned in separate ticks; missing entries leave under the loss rules (see "Missing items wait"). Each transaction SHALL write at most 500 rows and a retried scan SHALL resume where it stopped.

#### Scenario: Edited file

- **WHEN** an existing external file is overwritten with new bytes
- **THEN** the next scan publishes `dev.stube.files.file.updated` with `changed: ["content"]` and a higher `content_version`

#### Scenario: A watched move between directories

- **WHEN** a file moves between two indexed directories and the watcher has both pending
- **THEN** it scans their common ancestor, the row keeps its ID and one `dev.stube.files.file.moved` is published, not a delete and a create; if the two ends arrive in separate ticks and only one directory is pending, the scan may publish `trashed` for the old path and `created` with a new ID for the new one

### Requirement: What a scan skips

Scans SHALL never follow symlinks and SHALL skip entries that are neither regular files nor directories, directories on another filesystem when `one_filesystem` is true, and names that are not valid UTF-8, counting each kind in `last_scan`.

#### Scenario: Symlink pointing outside

- **WHEN** the mount directory contains a symlink `etc -> /etc`
- **THEN** the scan skips it, counts it in `last_scan.skipped_symlinks`, and no row exists for it

### Requirement: When scans run

Scans SHALL run after attaching (when the root is present), every `scan_interval`, on `POST /mounts/{id}/scan` by a household admin, and per directory after filesystem notifications where `watch` is on and the platform supports them.

#### Scenario: New photo on the NAS

- **WHEN** a file `2026/IMG_9.jpg` is copied into the mount's directory on a host with inotify
- **THEN** after the watcher's two-second quiet period the directory is eligible, and a periodic tick queues a targeted `files.mount-scan {dir}` for it — at most 16 scans per household per tick, oldest record first, so a directory over that budget waits for a later tick; one attachment's pending directories first coalesce to their common ancestor, and more than 32 of them become a scan of the mount root — and once that scan runs a row for the file exists and `dev.stube.files.file.created` is published with `origin: "external"` and `blake3: null`

#### Scenario: Rescan without manage

- **WHEN** a household member calls `POST /mounts/{id}/scan`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried rescan request

- **WHEN** the admin repeats `POST /mounts/{id}/scan` with the same `Idempotency-Key`
- **THEN** the stored 202 is returned and one scan job is queued

### Requirement: External files are confined to the mount

Reads of external files SHALL open the stored relative path beneath the mount's root without following any symlink, magic link or `..`, and without leaving the root's filesystem when `one_filesystem` is true; when the opened file's device and inode differ from the row's, the read SHALL answer 404 and queue a rescan of the directory.

#### Scenario: File swapped for a symlink after the scan

- **WHEN** after a scan `notes.txt` on disk is replaced by a symlink to `/etc/shadow` and a member downloads it
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, no byte of the target is read, and a rescan is queued

#### Scenario: Download without view

- **WHEN** a guest who cannot view the mount folder downloads an external file by ID
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: External files can be read

A caller with `view` on an external file SHALL read its current bytes over REST, WebDAV and MCP, with the ranges and conditional requests of a managed file. The validator SHALL change when the file's size or modification time does. A share link SHALL get 404 `urn:stube:problem:not-found`.

#### Scenario: Download in parts

- **WHEN** a member resumes the download of an unchanged external file with `Range` and `If-Range`
- **THEN** the response is 206 with the rest of the file

#### Scenario: The file changed during a paused download

- **WHEN** the file is changed on the disk and the member resumes the download with the earlier validator
- **THEN** the response is 200 with the whole file as it is now and another validator

#### Scenario: Read without view

- **WHEN** a member without `view`, or a member of another household, reads the file over REST, WebDAV or MCP
- **THEN** each answers 404 `urn:stube:problem:not-found` and nothing on the disk is opened

#### Scenario: Detached during a video

- **WHEN** the folder is detached, or the member loses `view`, while the member plays a video from it
- **THEN** the next range is refused

#### Scenario: Page or drawing on the disk

- **WHEN** a member opens an HTML or SVG file of a mounted folder with `disposition=inline`
- **THEN** it is an attachment with `nosniff` and the sandbox policy, as an uploaded file is

#### Scenario: Large folder attached

- **WHEN** a folder with 100,000 photos is attached and scanned
- **THEN** no job and no other module reads the content of any of them, and a member can open each one in Files

#### Scenario: Disk that does not answer

- **WHEN** eight reads are stuck on a disk and another member opens a file on it
- **THEN** that read answers 503 `urn:stube:problem:files:mount-unavailable` within a few seconds, and files on other disks open as usual

#### Scenario: Disk away

- **WHEN** the mounted disk is not there
- **THEN** the read answers 503 `urn:stube:problem:files:mount-unavailable` with `Retry-After: 300`

### Requirement: External files are read-only

No Files operation SHALL open an external path for writing; creating, replacing, renaming, moving, trashing or deleting external nodes SHALL fail with 403 and problem type `urn:stube:problem:files:read-only`.

#### Scenario: Rename an external file

- **WHEN** a member with `edit` on the mount folder renames an external file
- **THEN** the response is 403 with problem type `urn:stube:problem:files:read-only` and the host file keeps its name

### Requirement: External files can be copied into managed space

A member who may view an external file SHALL be able to copy it into managed space. The copy SHALL read the source through the safe opener, store its bytes as a new managed blob, and leave the external file unchanged.

#### Scenario: Copy into managed space

- **WHEN** a member copies an external photo into their home
- **THEN** the copy is a managed file with a blob, and the external file is unchanged

#### Scenario: Copy a folder with external descendants

- **WHEN** a member copies a managed folder containing an attached mount or external file
- **THEN** each external file is read through the safe opener into a managed blob, and no host path is opened directly

### Requirement: Missing items wait

An item that a scan no longer finds SHALL disappear for every person at once, from lists, search, links and shares, with a `trashed` event of `live: false`. It SHALL NOT be in the trash: no list, count, restore or permanent delete through REST, MCP or WebDAV knows it. The server SHALL keep its ID and grants for 30 days.

#### Scenario: Back after one missed scan

- **WHEN** a favourite photo in an album is missing in one scan and back at its path in the next
- **THEN** it has the same ID, one `dev.stube.files.file.restored` is published, and the favourite and its place in the album are as before

#### Scenario: Back with other content

- **WHEN** a missing file is back at its path with other bytes
- **THEN** `restored` and then `updated` with `changed: ["content"]` are published for the same ID

#### Scenario: Back at another path

- **WHEN** a file that an earlier scan missed appears at another path, or an item of another kind appears at its path
- **THEN** that is a new item with a new ID

#### Scenario: Nobody finds a missing file

- **WHEN** a member with access, or a link, opens a missing file by its ID, or an admin restores or deletes it through the trash
- **THEN** the response is 404

#### Scenario: Thirty days later

- **WHEN** an item has been missing for 30 days and the daily trash cleanup runs
- **THEN** its grants are removed and `deleted` is published, and the item is new if it ever comes back

### Requirement: Mount loss

When the mount root is missing, unreadable, empty although the last scan found entries, or has another device and inode than at attach, the attachment SHALL become `unavailable` without deleting any row; listings SHALL show its rows with `available: false`, reads SHALL answer 503 with problem type `urn:stube:problem:files:mount-unavailable` and `Retry-After`, and the server SHALL check every five minutes for the root to return.

#### Scenario: Disk unmounted

- **WHEN** the dataset behind a mount is unmounted, leaving an empty directory, and a scan runs
- **THEN** the mount becomes `unavailable`, no `trashed` or `deleted` event is published, and Photos keeps its library

#### Scenario: Disk comes back

- **WHEN** the dataset is mounted again with the same root identity
- **THEN** within five minutes the mount becomes `ready` after a full scan that publishes only real differences

#### Scenario: Download from an unavailable mount

- **WHEN** a member downloads a file of an unavailable mount
- **THEN** the response is 503 with problem type `urn:stube:problem:files:mount-unavailable` and `Retry-After: 300`

### Requirement: A replaced root needs an admin

A root that returns with a different device and inode SHALL keep the attachment `unavailable` until a household admin sends `POST /mounts/{id}/scan {accept_new_root: true}`.

#### Scenario: Dataset recreated

- **WHEN** the dataset behind a mount is destroyed and recreated empty at the same path
- **THEN** the mount stays `unavailable` and no row is deleted until an admin accepts the new root

#### Scenario: Member accepts a new root

- **WHEN** a household member sends `{accept_new_root: true}`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Mass removals are held

A scan that would take out more than 25 % of the mount's rows and more than 100 rows SHALL hold the removals (`state: "removal_held"`, `held_removals`) until a household admin confirms the exact count with `POST /mounts/{id}/scan {confirm_removals: n}`; another count SHALL answer 409 with problem type `urn:stube:problem:files:removal-count-changed`.

#### Scenario: Large deletion is held

- **WHEN** someone deletes 60 % of a 10 000-file library on the host and the scan runs
- **THEN** the mount becomes `removal_held` with `held_removals: 6000` and no row is deleted until an admin confirms 6000

#### Scenario: Confirmation by a member

- **WHEN** a household member sends `{confirm_removals: 6000}`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Detaching and configuration changes

Detaching SHALL answer 202 with a job that deletes the attachment's rows and its missing items in batches, publishing `deleted` events and removing tuples, then the mount folder, and SHALL never touch the host directory. Removing a mount from the configuration, or removing a household from its `households`, SHALL make existing attachments `unavailable` at the next startup without deleting rows.

#### Scenario: Detach

- **WHEN** an admin detaches `Media`
- **THEN** the response is 202, and when the job is done the folder is gone, each former file had a `dev.stube.files.file.deleted` event and the host directory is unchanged

#### Scenario: Detach while files are missing

- **WHEN** an admin detaches `Media` a day after a photo in it was deleted on the disk
- **THEN** the photo gets its `deleted` event now, so that Photos drops its previews and album places without waiting 30 days

#### Scenario: Detach without manage

- **WHEN** a member sends `DELETE /mounts/{id}`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried detach

- **WHEN** the admin repeats the detach with the same `Idempotency-Key`
- **THEN** the stored 202 with the same job is returned

#### Scenario: Household removed from the allow list

- **WHEN** the instance admin removes a household from `households` and restarts
- **THEN** that household's attachment is `unavailable` and its rows remain until an admin detaches it

### Requirement: Instance admins choose households

With scope `instance:admin`, `GET /api/v1/admin/files/mounts` SHALL list every configured mount (id, host path, read-only flag, configured, admin-set and effective households) and `PUT /api/v1/admin/files/mounts/{id}/households` (with step-up) SHALL replace its admin-set list. A household SHALL be allowed when it is in either list; removing it SHALL make its attachment `unavailable` within five minutes without deleting rows.

#### Scenario: Allow a household from the Admin app

- **WHEN** an instance admin puts `{"households": ["<H>"]}` for mount `media` that the configuration allows for no household
- **THEN** an admin of household H sees `media` in `GET /api/files/v1/mounts/available`

#### Scenario: Household admin on the instance route

- **WHEN** a household admin without `instance:admin` calls `GET /api/v1/admin/files/mounts`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Unknown mount id

- **WHEN** an instance admin puts households for `nosuch`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Repeated PUT

- **WHEN** the instance admin repeats the same PUT
- **THEN** the stored list is the same as after the first call (the route is a full-state set; `Idempotency-Key` is ignored for tokens without a household)

#### Scenario: Household removed by the admin

- **WHEN** the instance admin removes household H from the list and H has `media` attached
- **THEN** within five minutes H's attachment is `unavailable` and its rows remain
