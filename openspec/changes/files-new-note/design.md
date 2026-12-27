## Decisions

Reuse the name dialog, `NoteEditor` and the upload queue, so idempotency-key
retry, denied drafts and locked device copies behave as for other notes. The
create uses `on_conflict: "rename"`.

A window still holds one draft. A new note that reached the folder clears its
draft, so the next one can start.

## Data

No schema change, so no migration. No new CloudEvents. The note is an
ordinary `.md` file and exports as one.
