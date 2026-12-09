# Proposal

## Why

A mount scan can keep running after its Files window closes. The shell should show that work after reload and give people a way to see what is running, waiting, or ready for their attention.

## What changes

- Add transient service buttons to the status bar and a single **Background work** entry on compact screens. Details show the current phase, counts when available, a known wait reason, and a link to the module's authorized controls.
- Add an optional desktop sidebar with a **Background work** widget. The widget and the bar read the same snapshots. The sidebar is off by default and collapses away in compact mode.
- Extend authenticated UI manifest discovery with a typed activity provider contribution, following the command palette's registry model. The shell owns the rendering. Modules own the meaning and authorization of their status, through the same SDK contract for first- and third-party modules.
- Ship Files mount scans first. Add Photos thumbnails and Music indexing in follow-up groups by extending their existing planned status contracts.

## Capabilities

### New capabilities

- `shell-background-activity` defines discovery, authorized status, shell details, and the optional desktop widget.

## Impact

| Surface | Planned change |
| --- | --- |
| `GET /api/v1/ui/manifest` | Add optional per-module provider metadata. Retain the UI manifest's REST-only parity exemption for shell boot metadata. |
| `GET /api/v1/ui/desktop` and `PUT /api/v1/ui/desktop` | Add an optional sidebar preference to the existing desktop state. Retain its REST-only parity exemption for shell layout. |
| Files | Add `GET /api/files/v1/mount-scan-status` and `files_mount_scan_status` with the same service and authorization. |
| Photos and Music | Add the typed summary to planned `GET /api/photos/v1/status` and `photos_status`, and `GET /api/music/v1/library` and `music_library_status`. |
| SDK and shell | Add a registry contribution and the web response type. Reuse shell session, navigation, preferences, and UI components. |

HTTP failures follow RFC 9457. The toolbar and detail dialog follow WAI-ARIA Authoring Practices. Stube defines the provider record because browser UI standards do not describe module-owned job summaries.

## Non-goals

Inline job mutations, global job administration, new notification kinds, a system resource monitor, arbitrary widget markup, and mobile-native widgets are deferred. The sidebar does not introduce a desktop dashboard or launcher redesign. DSM is a layout reference. The change defines no Synology compatibility API.
