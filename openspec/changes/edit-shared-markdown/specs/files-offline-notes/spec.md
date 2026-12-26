## ADDED Requirements

### Requirement: Edit directions within Files

Signed-in Files on web and in General SHALL let a member edit a managed
Markdown note or open a local Markdown copy and raster map without network
access in an already open folder. Files SHALL treat text as inert, leave
originals intact and upload only on explicit request.

#### Scenario: Start from a shared note

- **WHEN** a signed-in traveler selects Edit note on a managed Markdown file in web Files or the Hub touch menu
- **THEN** Files loads up to 1 MiB of UTF-8 through the authorized content route, keeps the source editable offline and queues an explicit copy to that folder
- **AND** a denied read returns HTTP 404 `urn:stube:problem:not-found` without an editor or upload
- **AND** an existing draft stays available instead of being replaced by another selection

#### Scenario: Take a map out of coverage

- **WHEN** a member downloads the originals, disconnects, opens both local files and edits the note
- **THEN** the map and source remain readable and no transfer starts
- **AND** a denied server read returns HTTP 404 `urn:stube:problem:not-found` without exposing bytes

#### Scenario: Return to the shared folder

- **WHEN** a member requests a copy after someone else edited the note
- **THEN** Files queues the edit in the original folder and reports the assigned name on collision
- **AND** after revocation HTTP 404 `urn:stube:problem:not-found` creates no file and the edit remains available

### Requirement: Request a sibling via MCP

Files SHALL support the same explicit rename policy on REST create and MCP write.

#### Scenario: Retry a note copy

- **WHEN** an editor asks either surface to rename on conflict and repeats the same Idempotency-Key
- **THEN** each operation returns its assigned name without creating another sibling or replacing the original
- **AND** an unreadable parent returns HTTP 404 `urn:stube:problem:not-found` on either surface

#### Scenario: Preserve the existing write safeguards

- **WHEN** a caller omits `on_conflict` or supplies `fail` to `files_write` for an existing name
- **THEN** the tool refuses with HTTP 409 `urn:stube:problem:files:name-conflict`
- **AND** `rename` combined with `private_home_only: true` returns HTTP 403 `urn:stube:problem:forbidden`
- **AND** `replace` is outside the tool input schema and no existing bytes change

### Requirement: End stale web access to notes

The account menu SHALL warn that other tabs lose unsaved work and let the member cancel before a change. After a successful account-menu sign-out or household switch the web shell
SHALL dismiss the previous session's desktop in other tabs sharing the
same browser storage before letting the member use it again.

#### Scenario: Another tab has an open note

- **WHEN** a member signs out or changes households successfully from the web account menu
- **THEN** other web desktops sharing the session hide the old content and restart at the site root
- **AND** a page restored from browser history checks for intervening changes

#### Scenario: Denied change

- **WHEN** a switch is refused or sign-out fails
- **THEN** other tabs keep the current desktop and unsaved edits

### Requirement: Recover a private draft after closing Files

Web Files and Hub SHALL offer explicit encrypted device storage for a Markdown
snapshot. No passphrase, plaintext note, attachment or credentials SHALL be
persisted by this feature. Recovery SHALL never start a transfer.

#### Scenario: Recover directions after closing the window

- **WHEN** a signed-in traveler saves a locked draft, closes Files and returns to the same folder
- **THEN** the correct passphrase restores the saved name and text in the editor without uploading
- **AND** an incorrect passphrase, another account, household or folder cannot recover it
- **AND** a later explicit upload still checks current access and an unreadable folder returns HTTP 404 `urn:stube:problem:not-found`

#### Scenario: Protect an earlier save

- **WHEN** a different window has already saved a snapshot for the same folder
- **THEN** the editor cannot silently replace or delete that snapshot
- **AND** the member can explicitly confirm removal of the current device copy

#### Scenario: Update a locked snapshot safely

- **WHEN** a member explicitly confirms replacing the locked copy
- **THEN** a failed write preserves the previous snapshot
- **AND** later edits or another tab changing the copy invalidate the save confirmation
