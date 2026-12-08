## Why

Files can preview an uploaded MP3 before Music indexes it, but the web viewer buffers media into a Blob and caps previews at 64 MiB. A household should be able to open a large home video directly and send supported media to a TV or speaker.

## What Changes

- Keep basic photo viewing and native audio/video controls in Files. Stream seekable originals through the existing authenticated Files content endpoint (HTTP Range, RFC 9110).
- Add Google Cast and AirPlay on supported web and Flutter clients. Share receiver authorization across Files, Photos and Music. Keep platform discovery and playback controls in clients.
- Add a short-lived receiver grant for one readable item. Proposed REST endpoints: POST and DELETE /api/v1/media/grants and GET/HEAD /api/v1/media/receive/{token}. Issuance is REST-only under an explicit bearer-minting parity exemption. MCP exposes only media.revoke, which accepts a grant ID. Discovery and device selection are local UI actions.

## Capabilities

### New Capabilities
- direct-media-playback: direct previews, ranged playback and authorized receiver handoff.

### Modified Capabilities

## Impact

Affects the Files viewer, shell and mobile playback adapters, and shared authorization for receiver requests. Album browsing, transcoding and synchronized multi-room playback remain separate.
