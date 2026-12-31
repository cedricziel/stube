# Spec Delta: files-content

## Purpose

Puts bytes into Files through blob storage's resumable uploads or MCP and gets them out again with ranges, conditional requests and safe content headers, so large files survive bad networks and stored files can never run script in the web desktop.

## ADDED Requirements

### Requirement: Create a file from a completed upload

`POST /api/files/v1/files {parent, name, blob, media_type?, on_conflict?, modified_at?}` SHALL create a managed file referencing the blob with BLAKE3 hash `blob` when the caller holds `edit` on the parent, has scopes `files:write` and `core:upload` (which `core:write` includes), and its account holds an unexpired claim on the blob from a completed upload; without a claim it SHALL answer 404 with problem type `urn:stube:problem:not-found`.

#### Scenario: Guard a fresh private creation

- **WHEN** a caller sets `private_home_only: true` on POST /files and files_write
- **THEN** creation requires a fresh name in their own Home with only that account able to view the parent through direct, inherited, group or link access, serialized with authorization changes until commit
- **AND** a shared destination returns 403 `urn:stube:problem:forbidden` without creating anything and an identical retry of a successful keyed request replays the original item

#### Scenario: Upload and create

- **WHEN** a member completes a resumable upload of a 3 GiB video and posts its hash with parent `Videos` and name `trip.mp4`
- **THEN** the response is 201 with a file of size 3 GiB, `media_type: "video/mp4"` and `origin: "managed"`, and event `dev.stube.files.file.created` is published in the same transaction

#### Scenario: Hash without a claim

- **WHEN** a member posts the hash of a blob that only another member uploaded
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and no file exists

#### Scenario: Parent without edit

- **WHEN** a member creates a file in a folder where they are only a viewer
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Missing core write scope

- **WHEN** a token with `files:write` but without `core:upload` posts the request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Replace on conflict

- **WHEN** a file `notes.txt` exists and a member posts a new upload as `notes.txt` with `on_conflict: "replace"`
- **THEN** the existing file keeps its ID, gets the new content and a higher `content_version`, and event `dev.stube.files.file.updated` with `changed: ["content"]` is published

#### Scenario: Retried creation

- **WHEN** the client repeats the request with the same `Idempotency-Key` after losing the response
- **THEN** it receives the stored 201 response and only one file exists

### Requirement: Media type of new files

A new file's media type SHALL be the request's `media_type`, else the upload's media type, else the type guessed from the name, else `application/octet-stream`.

#### Scenario: Media type from the name

- **WHEN** a member creates `song.flac` from an upload created without `Content-Type` and posts no `media_type`
- **THEN** the file's media type is `audio/flac`

#### Scenario: Unknown type

- **WHEN** a member creates `data.xyz123` with no media type anywhere
- **THEN** the file's media type is `application/octet-stream`

### Requirement: Replace file content

`PUT /api/files/v1/files/{id}/content {blob}` SHALL replace a managed file's content under the same claim rule, when the caller holds `edit` on the file, honouring `If-Match`, and SHALL release the previous blob reference in the same transaction.

#### Scenario: Replace with a current ETag

- **WHEN** a member replaces a file's content with `If-Match` equal to its ETag
- **THEN** the response is 200 with a higher `version` and `content_version`, and the old blob is no longer referenced by the file
- **AND** a distinct overwrite in Home retains the old blob separately for the Home owner

#### Scenario: Replace without edit

- **WHEN** a member who only views the file sends the same request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Replace an external file

- **WHEN** a member replaces the content of a file on an external mount
- **THEN** the response is 403 with problem type `urn:stube:problem:files:read-only`

#### Scenario: Retried replace

- **WHEN** the client repeats the replace with the same `Idempotency-Key`
- **THEN** the stored response is returned and `content_version` increased once

### Requirement: Download with ranges and conditional requests

`GET` and `HEAD /api/files/v1/files/{id}/content` SHALL stream a file's bytes to callers holding `view`, with a strong `ETag` from the content version, `Last-Modified`, `Accept-Ranges: bytes`, single byte ranges (206), `If-Range`, `If-None-Match` (304) and `If-Match` (412), for managed and external files alike. A range outside the content SHALL yield 416 with problem type `urn:stube:problem:blobs:range-not-satisfiable`.

#### Scenario: Resume a download

- **WHEN** a client that received the first 100 MiB requests `Range: bytes=104857600-` with `If-Range` equal to the ETag
- **THEN** the response is 206 with the rest of the file and a matching `Content-Range`

#### Scenario: Content changed since the partial download

- **WHEN** the file's content was replaced and the client sends the old ETag in `If-Range`
- **THEN** the response is 200 with the full new content

#### Scenario: Download without view

- **WHEN** a member requests the content of another member's private file
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Unsatisfiable range

- **WHEN** a client requests `Range: bytes=5000-` of a 1000-byte file
- **THEN** the response is 416 with problem type `urn:stube:problem:blobs:range-not-satisfiable`

### Requirement: Content responses cannot run in the web origin

Every content response SHALL carry `X-Content-Type-Options: nosniff`, `Content-Security-Policy: sandbox; default-src 'none'; img-src 'self'; media-src 'self'`, `Cross-Origin-Resource-Policy: same-origin` and an RFC 6266 `Content-Disposition` with `filename*`.

#### Scenario: HTML is never inline

- **WHEN** a client requests an uploaded `page.html` with `?disposition=inline`
- **THEN** the response has `Content-Disposition: attachment` and the sandbox CSP

### Requirement: Inline display is allow-listed

A content response SHALL be `inline` only when `?disposition=inline` is requested and the media type is PNG, JPEG, GIF, WebP, AVIF, `audio/*`, `video/*`, `application/pdf` or `text/plain`; every other type, including HTML, SVG and XML, SHALL be `attachment`.

#### Scenario: Image inline

- **WHEN** a client requests a JPEG with `?disposition=inline`
- **THEN** the response has `Content-Disposition: inline; filename*=UTF-8''…` and `nosniff`

### Requirement: Folder archives

`GET /api/files/v1/folders/{id}/archive` SHALL stream a ZIP (stored entries, UTF-8 names, ZIP64 only where a size, offset or count needs it; change `zip-unpack-compat`) of the folder's live subtree to callers holding `view` on the folder, leaving out entries the caller cannot view, and listing external entries that could not be read in a final `_stube-skipped.txt` entry.

#### Scenario: Archive of a shared folder

- **WHEN** a member downloads the archive of a folder in which one subfolder is not visible to them
- **THEN** the ZIP contains every visible file under its relative path and nothing from the invisible subfolder

#### Scenario: Archive without view

- **WHEN** a member requests the archive of another member's private folder
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Content over MCP

`files_write` SHALL create or replace a file from `content` (UTF-8 text) or `content_base64` of at most 3 MiB decoded under the same permission and quota rules as REST, and `files_read` SHALL return a file's content as text when it is valid UTF-8 of at most 1 MiB and as base64 when it is binary of at most 1 MiB.

#### Scenario: Agent writes a note

- **WHEN** an agent calls `files_write {"parent": …, "name": "summary.md", "content": "# Trip"}` with an `idempotency_key`
- **THEN** a file `summary.md` of 6 bytes with media type `text/markdown` exists in that folder

#### Scenario: Agent reads text

- **WHEN** an agent calls `files_read` on a 2 KiB UTF-8 text file it can view
- **THEN** the result contains the text, and equals the body of `GET /files/{id}/content` for the same principal

#### Scenario: Verify an encrypted original

- **WHEN** a member calls `files_read` with the global file `id` of an authorized binary original of at most 1 MiB
- **THEN** decoding `content_base64` gives the same stored bytes as REST, with no decryption or key input. Valid UTF-8 bytes round-trip through `content`. The output is untrusted.
- **AND** after revocation the same requests return `urn:stube:problem:not-found` (404), without content

#### Scenario: Write over quota

- **WHEN** an agent writes 2 MiB into a household whose quota has 1 MiB left
- **THEN** the tool fails with problem type `urn:stube:problem:insufficient-storage` (HTTP status 507) and no file is created

#### Scenario: Read without view

- **WHEN** an agent calls `files_read` on a file its account cannot view
- **THEN** the tool fails with problem type `urn:stube:problem:not-found`

#### Scenario: Retried write

- **WHEN** an agent repeats `files_write` with the same `idempotency_key` and arguments
- **THEN** it receives the stored result and only one file exists

#### Scenario: REST and MCP produce the same file

- **WHEN** a member creates `a.txt` through upload plus `POST /files` and the same bytes as `b.txt` through `files_write`
- **THEN** both files have the same size, media type and blob hash

### Requirement: MCP content limits

Content above the MCP limits SHALL fail with problem type `urn:stube:problem:payload-too-large` and a `detail` naming the REST download path. The resource `stube:files:file:<uuid>` SHALL return content up to 4 MiB under the same `view` check.

#### Scenario: Large file over MCP

- **WHEN** an agent calls `files_read` on a 50 MiB video it can view
- **THEN** the tool fails with problem type `urn:stube:problem:payload-too-large` (HTTP status 413) whose `detail` names `/api/files/v1/files/{id}/content`

#### Scenario: Verify a larger original

- **WHEN** a member with an approved Files read calls `resources/read` on a visible managed file up to 4 MiB
- **THEN** its text or decoded blob equals the REST download, including opaque encrypted bytes. Over 4 MiB yields `-32602` with `urn:stube:problem:payload-too-large` (413) and the REST path.
- **AND** access from another household or after revocation returns the same error as an invisible file

#### Scenario: Resource of an invisible file

- **WHEN** an agent reads the resource `stube:files:file:<uuid>` of a file its account cannot view
- **THEN** the response is a JSON-RPC error `-32602` carrying problem type `urn:stube:problem:not-found`

