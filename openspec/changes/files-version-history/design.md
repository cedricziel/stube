# Previous version in Home

## Context

Files already has trash and a content version counter. A counter cannot recover bytes once storage reclaims them.

## Goals / Non-Goals

Recover one mistaken save even after garbage collection. Keep the current file's identity, name, location and sharing. No promise of recovery after repeated saves or permanent deletion.

## Decisions

- Store one row per file in `m_files.previous_versions` with forced household RLS, household and file keys, Home account, version, replacement time, size, media type and blob reference identity. One slot bounds growth and allows undoing a restore. Show the limit beside the action.
- On a distinct replacement, lock the file, retain the old bytes under a separate Files object using the authorized source reference path, release the superseded history and finish normal replacement in one household transaction. Include retained bytes in ordinary storage accounting. Fail atomically if retention cannot fit. Never depend on the garbage collection grace period.
- Authorize the Home account with live view and edit rights on every call, including agents acting for it. Apply read scopes to listing and write scopes to restore. Keep history out of search, shares and copies. Ignore history in trash and release on purge or loss of Home ownership. Limit restore to the original Home.
- List returns the current content tag and zero or one entry. Restore checks that tag and the selected version under lock. Promote the saved bytes through the regular content update path, publish one `dev.stube.files.file.updated` with content changed and return the new tag. Release history on cross-space moves and clean up departed owners in the existing household retention pass. Consume no events. No Module or ModuleCtx changes.
- Reuse the Files details panel and confirmation pattern. Remind the person that anyone with access to this file can read the restored contents. Offer cancel. On success refresh the open file and offer undo.

## Risks / Trade-offs

Frequent autosaves can displace the useful copy. Describe exactly which save survives. The active document remains an ordinary file in exports. History adds storage references and metadata, no new file format.

## Migration Plan

Add the empty table and a nullable pending create media type on nodes in a schema-only migration. Existing files gain history on their next qualifying overwrite. For rollback pause writes, preserve previous copies in a verified backup, release history references through Files, drop the table and pending column and return to the prior binary. Live files are unchanged.

### Account-bound retention

Add `Blobs::retain` with a denying default in module contract 1.15.0. Its WIT mapping is `retain(hash, source, owner, account) -> result<blob-meta, blob-error>`, with the principal and transaction implicit. The host checks both objects belong to the calling module, the source holds the bytes, the writer can view it and the beneficiary currently holds both own and view on it. Keep the existing quota checks and return authoritative metadata from the locked blob in this transaction. Files derives own only from the Home root owner. No web contract change.
