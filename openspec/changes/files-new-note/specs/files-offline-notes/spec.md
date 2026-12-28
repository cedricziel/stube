## ADDED Requirements

### Requirement: Start a new note

Signed-in Files on web and in Hub SHALL offer New note in a folder that takes
new files, and SHALL create `<name>.md` there only on explicit request.

#### Scenario: Write a note without a local file

- **WHEN** a member chooses New note, names it `Shopping`, writes text and chooses Create note
- **THEN** `Shopping.md` is created in the open folder through `POST /api/files/v1/files`, the same result `files_write` gives that member
- **AND** nothing is sent before Create note
- **AND** an existing `Shopping.md` stays unchanged and Files reports the new note's assigned name
- **AND** a retry with the same `Idempotency-Key` creates no further file

#### Scenario: Cannot add files

- **WHEN** the folder is view-only, on an external disk or not a folder view
- **THEN** New note is hidden or disabled
- **AND** a create refused after the editor opened returns HTTP 404 `urn:stube:problem:not-found`, creates no file and keeps the draft
