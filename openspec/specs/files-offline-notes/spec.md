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
