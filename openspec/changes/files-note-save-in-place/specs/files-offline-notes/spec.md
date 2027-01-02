## ADDED Requirements

### Requirement: Save a note in place

When Files knows the version a note's text is based on, **Save note** SHALL
replace that note's content only if it is still at that version, and SHALL say
before saving that it updates the note. The base version SHALL be kept with the
draft through offline editing, **Resume note** and the locked device copy.

#### Scenario: Save the same note twice

- **WHEN** a member edits `Trip.md`, chooses Save note, edits again and saves again
- **THEN** both saves replace `Trip.md`, no other file appears and the editor stays on it
- **AND** unchanged text cannot be saved, and replacing content with identical bytes and no new metadata creates no new version
- **AND** the earlier text stays restorable (`files-note-versions`)

#### Scenario: Someone else changed the note

- **WHEN** another person or window saved `Trip.md` after it was opened and the member chooses Save note
- **THEN** the replace returns HTTP 412 `urn:stube:problem:precondition-failed`, `Trip.md` keeps their text and the edit is created as a sibling
- **AND** Files names both files, says nothing was overwritten and continues editing the sibling

#### Scenario: Lost reply

- **WHEN** a save commits and its reply is lost, and the member saves again
- **THEN** the retry repeats the same `Idempotency-Key` and creates no second version and no sibling

#### Scenario: Note renamed or moved

- **WHEN** the note was renamed or moved since it was opened and the member can still edit it
- **THEN** Save note updates that file and Files says that it was renamed or moved

#### Scenario: Note deleted or access revoked

- **WHEN** the note was trashed or the member can no longer see it
- **THEN** the save returns HTTP 404 `urn:stube:problem:not-found`, nothing is written, the draft stays and the message does not say which happened

#### Scenario: View only

- **WHEN** the member can see the note but no longer edit it
- **THEN** the save returns HTTP 403 `urn:stube:problem:forbidden`, nothing is written and the draft stays

#### Scenario: Quota or connection

- **WHEN** a save returns HTTP 507 `urn:stube:problem:insufficient-storage` or does not reach the server
- **THEN** the note is unchanged, the draft stays and Save note can be chosen again

#### Scenario: Which storage is full

- **WHEN** a note save returns that 507 with `scope` `account`, `household` or `instance`
- **THEN** the window says whose storage is full and whether to free space, ask a household admin or ask who runs the server, and that the text is still there, in the window's language

#### Scenario: Unknown base version

- **WHEN** the text comes from a local file or a locked copy saved without a version
- **THEN** Files offers only a separate copy

#### Scenario: Save a copy on purpose

- **WHEN** a member chooses Save a copy
- **THEN** Files creates a separate file and leaves the note unchanged

#### Scenario: Save after creating a new note

- **WHEN** a member creates a new note and keeps editing it
- **THEN** Save note replaces the file that was just created

### Requirement: Replace a note through MCP

`files_replace` SHALL replace a managed file's content only for the required
`if_match`, the `content_etag` returned by `files_read`, under the same
authorization check as `PUT /api/files/v1/files/{id}/content`.

#### Scenario: An assistant updates a note

- **WHEN** an assistant with write access reads a note and calls `files_replace` with its `content_etag`
- **THEN** the note has the new content and the result carries the new `content_etag`
- **AND** repeating the call with the same `idempotency_key` returns the same result without another version

#### Scenario: Stale or missing version

- **WHEN** the note changed after the read, or `if_match` is absent
- **THEN** nothing changes and the call fails with 412 `urn:stube:problem:precondition-failed`, or 400 `urn:stube:problem:validation` when absent

#### Scenario: Denied replace

- **WHEN** the caller cannot see the file
- **THEN** MCP and REST both return 404 `urn:stube:problem:not-found`, and a viewer gets 403 `urn:stube:problem:forbidden` on both

## MODIFIED Requirements

### Requirement: Edit directions within Files

Signed-in Files on web and in General SHALL let a member edit a managed
Markdown note or open a local Markdown copy and raster map without network
access in an already open folder. Files SHALL treat text as inert, send
nothing while the member writes, and change a note only when the member
chooses Save note, closes the editor or leaves (`files-notes`, "Leaving a note
saves it").

#### Scenario: Start from a shared note

- **WHEN** a signed-in traveler selects Edit note on a managed Markdown file in web Files or the Hub touch menu
- **THEN** Files loads up to 1 MiB of UTF-8 and its version through the authorized content route, keeps the note editable offline and sends nothing
- **AND** a denied read returns HTTP 404 `urn:stube:problem:not-found` without an editor or upload
- **AND** an existing draft stays available instead of being replaced by another selection

#### Scenario: Take a map out of coverage

- **WHEN** a member downloads the originals, disconnects, opens both local files and edits the note
- **THEN** the map and source remain readable and no transfer starts
- **AND** a denied server read returns HTTP 404 `urn:stube:problem:not-found` without exposing bytes

#### Scenario: Return to the shared folder

- **WHEN** a member asks for a copy after someone else edited the note
- **THEN** Files queues the edit in the original folder and reports the assigned name on collision
- **AND** after revocation HTTP 404 `urn:stube:problem:not-found` creates no file and the edit remains available
