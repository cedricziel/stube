# files-offline-notes Specification

## Purpose

Carry shared directions and their attachments beyond network coverage and
bring edits home without overwriting another person's work.

## Requirements

### Requirement: Take directions offline

Signed-in Files in a browser without a directory picker SHALL offer a folder ZIP from Details for an available managed
folder. Extraction SHALL preserve readable Markdown bytes and the relative
names and bytes of authorized attachments.

#### Scenario: Open directions without reception

- **WHEN** a member downloads a trip folder and extracts it before disconnecting
- **THEN** a local editor can read directions.md and map.png remains beside it
- **AND** an unreadable child is omitted and a hidden folder request returns HTTP 404 `urn:stube:problem:not-found` without a download

### Requirement: Bring back the edit as a separate file

Files SHALL allow the member to upload the edited Markdown after reconnecting,
preserve a same-named server file and identify the returned copy by its saved name.

#### Scenario: Two people edit the directions

- **WHEN** another editor changes directions.md while the first member edits the extracted copy and uploads it to the same folder on reconnect
- **THEN** Files confirms the upload with the server-assigned sibling name and a fresh export contains both texts and the original attachment
- **AND** replaying the create with the same Idempotency-Key creates no further sibling
- **AND** a member without visibility receives HTTP 404 `urn:stube:problem:not-found` on create, no success indication and no new file

### Requirement: Save an offline folder in Hub

Hub SHALL offer Download ZIP in Details for an available managed folder. Files SHALL send only its global ID to the host, which SHALL resolve the name and stream the signed-in archive to a private temporary file, offer the platform save dialog and remove temporary data after every outcome.

#### Scenario: Take a trip folder offline without a browser

- **WHEN** a member chooses Download ZIP for Trip
- **THEN** the platform offers Trip.zip with the server archive bytes and the hosted page stays open without receiving those bytes
- **AND** cancellation shows no success and starts no browser download

#### Scenario: Lose access before downloading

- **WHEN** the archive returns HTTP 404 `urn:stube:problem:not-found` after lookup or the household changes before the dialog opens
- **THEN** no dialog opens and no copy is offered through a browser

#### Scenario: An older app saves individual files only

- **WHEN** a host provides objects.save without declaring objects.folderArchives
- **THEN** Files hides Download ZIP and still offers individual file saves

#### Scenario: Long names

- **WHEN** the archive name would exceed 255 UTF-8 bytes
- **THEN** the app shortens the folder name at a character boundary and keeps the .zip extension
