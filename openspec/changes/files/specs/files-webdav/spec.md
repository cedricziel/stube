# Spec Delta: files-webdav

## Purpose

Lets desktop file managers and sync tools (Finder, Windows Explorer, GNOME Files, Dolphin, rclone) mount a member's spaces over WebDAV (RFC 4918) with app passwords, using the same service layer and authorization as the REST API.

## ADDED Requirements

### Requirement: WebDAV mount and layout

Files SHALL serve WebDAV classes 1 and 2 under `/dav/files/` as a protocol mount, with `/dav/files/home/` mapping to the caller's home space and `/dav/files/spaces/<name>/` to each other space the caller can view. `OPTIONS` SHALL answer with `DAV: 1, 2`, `MS-Author-Via: DAV` and the supported methods. Errors SHALL be WebDAV responses, not problem documents.

#### Scenario: Mount in Finder

- **WHEN** a member connects Finder to `https://host/dav/files/` with their username and an app password scoped `files:read files:write`
- **THEN** a Depth 1 `PROPFIND` on `/dav/files/` returns `home/` and one entry per visible shared space

#### Scenario: Wrong app password

- **WHEN** a client sends Basic credentials with an unknown app password
- **THEN** the response is 401 with `WWW-Authenticate: Basic realm="stube"` and `Bearer`

#### Scenario: Files disabled for the household

- **WHEN** the household turned Files off and a client sends `PROPFIND /dav/files/`
- **THEN** the response is 404

### Requirement: Reading over WebDAV

`PROPFIND` with Depth 0 or 1 SHALL return `resourcetype`, `displayname`, `getcontentlength`, `getcontenttype`, `getetag`, `getlastmodified`, `creationdate`, `supportedlock`, `lockdiscovery`, the dead properties stored for the resource and `stube:id` (global ID) for each resource the caller can view; `Depth: infinity` SHALL be refused with 403 and `DAV:propfind-finite-depth`. `GET` and `HEAD` SHALL behave as the REST download, including ranges and conditional requests.

#### Scenario: Listing a folder

- **WHEN** a client sends a Depth 1 `PROPFIND` for `/dav/files/home/Taxes/`
- **THEN** the 207 multistatus lists the folder and each visible child with the same ETags as the REST API

#### Scenario: Infinite depth

- **WHEN** a client sends `PROPFIND` with `Depth: infinity`
- **THEN** the response is 403 with a `DAV:error` body containing `propfind-finite-depth`

#### Scenario: Invisible resource

- **WHEN** member B requests `/dav/files/spaces/<A's handed-over home>/` without being able to view it
- **THEN** the response is 404

### Requirement: Writing over WebDAV

`PUT`, `MKCOL`, `DELETE`, `COPY`, `MOVE` and `PROPPATCH` SHALL perform the same operations as the REST API with the same permissions: `PUT` creates or replaces a file through blob storage honouring `If-Match` and `If-None-Match: *`, and `DELETE` moves to the trash. `PROPPATCH` SHALL store up to 64 dead properties of up to 4 KiB per resource and refuse live properties with 403 per property. Protocol routes SHALL ignore `Idempotency-Key`.

#### Scenario: Save from a desktop app

- **WHEN** a client sends `PUT /dav/files/home/Docs/letter.odt` with 80 KiB
- **THEN** the response is 201, and the file appears in `GET /api/files/v1/folders/{Docs}/children`

#### Scenario: Write without permission

- **WHEN** a viewer of a shared folder sends `PUT` into it
- **THEN** the response is 403 and nothing is stored

#### Scenario: Write with a read-only app password

- **WHEN** a client authenticated with an app password scoped `files:read` sends `MKCOL`
- **THEN** the response is 403

#### Scenario: Over quota

- **WHEN** a `PUT` exceeds the account quota
- **THEN** the response is 507 and no file is created

#### Scenario: Missing parent

- **WHEN** a client sends `MKCOL /dav/files/home/a/b/` and `a` does not exist
- **THEN** the response is 409

#### Scenario: Retried PUT with an Idempotency-Key

- **WHEN** a client repeats an identical `PUT` with the same `Idempotency-Key` header
- **THEN** the header is ignored, the second `PUT` replaces the content with the same bytes, and exactly one file exists

#### Scenario: Save a large file

- **WHEN** a client sends a `PUT` of more than 1 MiB, however long the upload takes
- **THEN** it is stored; one over `blobs.max_upload_size` answers 413 and stores nothing

#### Scenario: Cut-off upload

- **WHEN** the body of a replacing `PUT` ends in an error before it is complete
- **THEN** the file keeps its old contents

#### Scenario: Stalled upload

- **WHEN** a `PUT` receives no byte for 60 seconds, or is not complete within `blobs.upload_expiry`
- **THEN** the response is 408, the file keeps its old contents, and the bytes set aside for the upload no longer count against a quota

#### Scenario: Oversized XML

- **WHEN** a `PROPFIND`, `PROPPATCH` or `LOCK` body exceeds 1 MiB
- **THEN** the response is 413

### Requirement: Free space over WebDAV

A `PROPFIND` that asks for `DAV:quota-available-bytes` or `DAV:quota-used-bytes` by name SHALL receive them for every collection (RFC 4331). Available SHALL be what the caller can still write: free disk space after the reserve, or what is left of a quota where that is less, within the limits the blob store sets for what a caller is told. `allprop` SHALL NOT include them; files and external mounts SHALL NOT have them.

#### Scenario: Mac network drive

- **WHEN** a client asks for both properties on `/dav/files/`
- **THEN** it receives the bytes the caller holds and the bytes still writable

#### Scenario: Quota below free disk space

- **WHEN** the caller's account quota has 13 bytes left and the disk has more
- **THEN** available is 13

#### Scenario: Household quota

- **WHEN** a member without `core/household#manage` asks while the household quota is nearly full
- **THEN** available does not depend on it

#### Scenario: External mount

- **WHEN** a client asks for them on a folder of an external mount
- **THEN** that folder has neither property

#### Scenario: Figures unavailable

- **WHEN** the storage figures cannot be read
- **THEN** the listing is answered without the two properties

#### Scenario: Value stored earlier

- **WHEN** a dead property with one of the two names is stored for a folder
- **THEN** it is ignored

#### Scenario: Folder the caller cannot see

- **WHEN** a client asks for them on a space the caller cannot view
- **THEN** the response is 404 and carries no figures

### Requirement: WebDAV copy and move

`MOVE` and `COPY` SHALL honour `Destination` (same server and mount only, else 502) and `Overwrite` (`F` with an existing target → 412; `T` trashes the target first). A folder `COPY` of more than 10 000 nodes SHALL be refused with 403 before anything is copied.

#### Scenario: Copy too large

- **WHEN** a client sends `COPY` of a folder with 12 000 descendants
- **THEN** the response is 403 with a `stube:copy-too-large` error element and nothing is copied

#### Scenario: Move with Overwrite F

- **WHEN** a client moves `x.txt` onto an existing `y.txt` with `Overwrite: F`
- **THEN** the response is 412 and both files are unchanged

### Requirement: WebDAV locks

Files SHALL support exclusive write locks (`LOCK`, `UNLOCK`, `lockdiscovery`, `If` headers) with timeouts of at most 3600 seconds, SHALL create an empty file for a `LOCK` on an unmapped URL, SHALL answer 423 to WebDAV writes on a node locked by another lock without its token, and SHALL refuse REST and MCP writes to a node locked by another account with 409 and problem type `urn:stube:problem:files:locked`.

#### Scenario: Office lock and save

- **WHEN** a client locks `budget.xlsx`, then saves it with `PUT` and the lock token in `If`
- **THEN** the save succeeds and `UNLOCK` releases the lock

#### Scenario: Write to a locked file without the token

- **WHEN** another client sends `PUT` to the locked file without the token
- **THEN** the response is 423

#### Scenario: REST write to a file locked by someone else

- **WHEN** member B renames over REST a file that member A locked over WebDAV
- **THEN** the response is 409 with problem type `urn:stube:problem:files:locked`

#### Scenario: Lock without permission

- **WHEN** a viewer sends `LOCK` on a file
- **THEN** the response is 403 and no lock exists

#### Scenario: Expired lock

- **WHEN** a lock's timeout passed without refresh
- **THEN** writes without the token succeed and `lockdiscovery` is empty

### Requirement: External mounts over WebDAV are read-only

Resources on external mounts SHALL be readable over WebDAV and every write method on them SHALL be refused with 403.

#### Scenario: PUT into a mount

- **WHEN** a client sends `PUT` into a folder of an attached external mount
- **THEN** the response is 403 and nothing is written on the host
