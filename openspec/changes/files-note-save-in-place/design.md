## Decisions

- The base version is the `ETag` of the bytes the editor loaded. It is kept
  with the draft, including the locked device copy (a new optional field, so
  older copies still open and save as copies).
- Save uses the existing conditional `PUT /files/{id}/content` after a
  resumable upload. No new REST route. The response carries the `ETag` of this
  write, so a later save by someone else is never adopted as the base.
- On 412 the editor reads the current content. Equal bytes mean the save
  already happened (a lost reply, or the same text), and the editor continues
  from that version. Otherwise it creates a sibling with
  `on_conflict: "rename"` and continues from the sibling.
- A save follows the file. A renamed or moved note is still the same note, so
  it is updated and Files says that it moved. A trashed or hidden note answers
  404: nothing is written and the draft stays.
- Save runs in the editor, not in the upload queue: the editor needs the new
  version, and closing the window does not stop a request already started.
- An attempt keeps its `Idempotency-Key` until the server answers
  definitively.
- `files_replace` shares the lock, authorization and version check with REST
  and commits its replay record with the content. It is annotated destructive,
  like `files_restore_version`.

## Data

No schema change, so no migration. No new CloudEvents:
`dev.stube.files.file.updated` as for any replace. Export is unchanged.

## Risks

Version history keeps one previous save, only for files in a Home, readable by
that Home's owner. Notes in other spaces have no earlier version after a save.
This change does not widen history.
