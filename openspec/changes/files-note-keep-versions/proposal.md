# Keep every version of a Markdown note

## Why

Until now every edit of a note left a separate file behind, so no earlier text
was lost. Saving in place replaces the note, and Files keeps only one previous
save, only in a Home. A second save drops the first text for good.

## What Changes

- Files keeps every displaced save of a managed Markdown note (`.md`,
  `.markdown`), from the first overwrite after the update, whichever client
  writes it. There is no count or age limit.
- In a shared folder, whoever may edit the note can list and restore its
  versions. In a Home only the owner can, as today.
- Versions saved while a note was in someone's Home stay readable only by that
  owner wherever the note goes.
- Versions saved in a shared folder are shown only while the note is in that
  shared folder.
- Versions use storage. A save that does not fit is refused.
- `GET /files/{id}/versions` lists every version in pages and keeps the old
  `previous` field. MCP `files_versions` matches it.
- The blob store gains one operation: keep a displaced blob at the cost of the
  account whose write displaced it, without granting that account a claim.

Other files keep today's rule: one previous save, only in a Home.

## Capabilities

### New Capabilities

- `files-note-versions`: every earlier save of a note, who may see it and what it
  costs.

## Impact

Files server, web module and MCP; `stube-sdk` and `stube-blobs` for the new blob
operation (module contract minor bump). Two schema-only migrations (Files and `core/blobs`). No Dart
change, no reindex. `files-version-history` now applies to files that are not
Markdown notes.
