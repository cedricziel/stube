## Why

Travelers with downloaded directions and a map currently need another editor
and must find the right file again to upload. Let them read both and edit
the note inside Files, then bring back a copy without losing a concurrent edit.

## What Changes

- Open local UTF-8 Markdown and a raster image in the Files web module,
  including its General app host. Queue only the edited note on request.
- Offer direct editing from a managed folder.
- Extend the Files MCP write tool with opt-in rename matching existing
  POST /files. No new REST endpoints or core services.

## Capabilities

### Modified Capabilities

- `files-offline-notes`: edit portable originals inside Files.

## Impact

Files web UI and MCP. Use RFC 7763 Markdown and existing resumable uploads.
No rich HTML, automatic sync, external mounts, background credentials or
offline login. Proof is two readable notes and one unchanged map after reconnect.
