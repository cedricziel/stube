## Why

Travelers with downloaded directions and a map currently need another editor
and must find the right file again to upload. Let them read both and edit
the note inside Files, then bring back a copy without losing a concurrent edit.

## What Changes

- Open local UTF-8 Markdown and a raster image in the Files web module,
  including its General app host. Queue only the edited note on request.
- Offer direct editing from a managed folder.
- Dismiss stale web desktops after account-menu sign-out or household switch in another tab to protect open notes.
- Let a member explicitly lock a note on this device and recover it after closing Files in web or Hub.
- Extend the Files MCP write tool with opt-in rename matching existing
  POST /files. No new REST endpoints or core services.

In web Files and General, open the destination folder and choose **Upload →
Edit offline note**. Both use POST /api/files/v1/files. Device recovery
and physical phone evidence remain tracked in
[#1827](https://github.com/cedricziel/stube/issues/1827).

## Capabilities

### Modified Capabilities

- `files-offline-notes`: edit portable originals inside Files.

## Impact

Files web UI and MCP. Use RFC 7763 Markdown and existing resumable uploads.
No rich HTML, automatic sync, external mounts, background credentials or
offline login. Proof is two readable notes and one unchanged map after reconnect.
