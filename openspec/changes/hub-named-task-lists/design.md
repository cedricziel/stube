## Decisions

Stack on native Tasks. Wait for the server contract before merge. Page through lists using the mount client. Keep selection by UUID, pass it on both paged reads and both creates, and send the displayed revision on rename. Keep drafts and retries bound to one list. A stale rename reloads the authoritative name. Clear all data on access loss. A failed list read blocks edits.

## Scope

No schema, local storage, export, CloudEvents or SDK changes. The server supplies the existing shopping and chore lists, including their original contents.
