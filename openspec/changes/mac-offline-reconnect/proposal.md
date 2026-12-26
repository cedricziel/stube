# Reconnect an edited Mac folder

## Why

After #1966 and #1967 a member can keep an itinerary in Hub’s private folder, but Check now treats their offline edit as a difference forever. They need to reopen Hub after a trip and see their saved itinerary in Files, or find both drafts if someone edited it at home.

## What Changes

- Keep existing pairings receive-only. Offer a separate local choice to sync edits to verified direct documents. Show pending edits offline, even after restart.
- Reconcile on return to the foreground, on reconnect while Hub is open and on Check now. Publish only to the same managed file in the confirmed Home folder. Preserve both drafts on conflict.
- Close the move-during-upload gap before enabling publication. Use RFC 9110 conditional requests, the existing resumable upload protocol and RFC 9457 problems.

## Capabilities

### New Capabilities

- `mac-offline-reconnect` extends the receive-only Mac experience defined by desktop-folder-sync groups 12 and 13.

### Modified Capabilities

None in the archived specifications.

## Impact

Files module and Hub client only. Reuse GET and PUT /api/files/v1/files/{id}/content. Add a fail-closed destination condition to replacement as described in the design. Reuse GET and POST /api/files/v1/folders/{id}/sync-report. No new MCP tools or scopes. The owner checks the same coarse observation through files_sync_report, web Files and embedded Files. Device consent stays in Hub Settings → Offline folder.

[Issue #1824](https://github.com/cedricziel/stube/issues/1824) retains per-device controls, Finder interaction evidence and broader sync. Exclude new local files, nested folders, external mounts, rename or delete propagation, unattended background services and Nextcloud compatibility.
