## Why

A member away from a Linux laptop cannot tell whether it reported trouble syncing a Home folder. For #1824, let them check the most recent report from that folder in Files, including when it is too old to rely on.

## What Changes

- Files adds GET and POST /api/files/v1/folders/{id}/sync-report and the read-only files_sync_report MCP tool. Only a signed-in user client submits observations. Agents cannot manufacture laptop reports.
- Show the same report in Files folder details on the web and inside General's embedded Files view. A member can see a conflict reported by the laptop there and through MCP without disclosing local paths.
- Use HTTP semantics (RFC 9110) and RFC 9457 problems. There is no standard for a Stube client reporting a sync pass.

## Capabilities

### New Capabilities

- `files-sync-report` covers the last client observation for an owned folder.

## Impact

Files module only. No new scopes, remote actions, file contents, device names, compatibility layer or device attestation. Per-device control, physical device proof and broader sync management remain under #1824.
