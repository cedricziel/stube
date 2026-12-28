# Undo an accidental overwrite

## Why

Someone saves a blank document over yesterday's budget. Trash cannot help because the file still exists. The person who owns the Home folder should be able to recover the last distinct contents without asking the server administrator.

## What Changes

- Keep one previous version per managed file in Home from the first overwrite after rollout. Show when it was replaced and its size in Files.
- Let the Home owner restore it in place after a warning about current recipients. Restoring again reverses that decision.
- Defer longer history, external storage, shared spaces, previous-version downloads and bulk recovery. Server backups remain essential.

Markdown notes keep every version instead: see `files-note-keep-versions`.

## Capabilities

### New Capabilities

- `files-version-history` covers the previous version and safe restoration.

### Modified Capabilities

None archived. This extends the active Files plan beyond its original exclusion of versions. The current file still releases its old reference on replacement. History holds a separate reference.

## Impact

Files owns this change. Under `/api/files/v1/files/{id}`, add `GET /versions` and `POST /versions/{version}/restore` with MCP tools `files_versions` and `files_restore_version`. Use RFC 9110 conditional requests and RFC 9457 errors. No WebDAV history extension. Existing writes, including WebDAV content updates, retain the previous version.

### Private storage accounting

Blob references determine who can renew a claim, a cross-cutting storage and authorization concern. A reference charged to a shared editor would let the editor reclaim the previous file after revocation. Extend the SDK so only a verified owner pays for and can renew this private reference. No extra HTTP or MCP surface.
