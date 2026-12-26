# Edit a household document on a laptop without Wi-Fi

## Why

A member who downloads a trip itinerary before leaving home must remember to upload their changes and check whether someone edited it while they were away. They should be able to save in their usual editor and see the same itinerary in Files after reconnecting, with both drafts available if another person edited it too.

## What Changes

- Pair one managed Files folder with a new local folder. Explain what will remain on the laptop, even after disconnection.
- Keep existing documents available offline and transfer edits in both directions while the desktop client runs. Show pending work, last successful check and actions for anything that needs attention.
- Preserve both drafts on conflict. Never silently propagate removal. Let the member disconnect without erasing either copy.

## Capabilities

### New Capabilities

- `desktop-folder-sync` covers offline access, safe reconciliation and stopping a folder pairing.

### Modified Capabilities

None. The active Files change excludes desktop clients from its own scope and already provides the server operations.

## Impact

A desktop client of the Files module uses existing listing, download and conditional replacement operations under RFC 9110. No new or changed REST endpoints, MCP tools, resources or core services. The pilot covers existing regular files in one folder. New file publication, recursive sync, renames, deletion propagation, external mounts, virtual files and Nextcloud client compatibility are out of scope.

Linux members can choose a Home folder, verify copies and stop sync in a window without a terminal. Only sign-in uses the system browser. This uses existing Files operations. Cross-client status and control remain outstanding under #1824.

The Linux window provides the local setup and monitor. Existing Files REST listings, content and upload operations still carry the data. Files on the web shows verified edits. [#1824](https://github.com/cedricziel/stube/issues/1824) stays open for paired status and control through REST, MCP, web Files and the General app, plus cross-client denial, replay and physical device evidence. A remote client cannot choose a local path or grant access to new local files.
