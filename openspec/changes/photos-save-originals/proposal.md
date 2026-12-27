## Why

Someone viewing a shared holiday album on an iPhone or iPad has to leave Stube to save all the originals together. The smallest proof is opening the resulting ZIP in Files after saving from that album in Stube Photos.

## What Changes

Add Save ZIP to Files to one visible nonempty album in the Photos app on iOS. Explain location metadata and possible omissions, stream to private scratch space and offer the finished ZIP in the system save picker. Keep cancellation distinct from success. Hub members can do the same from the embedded Photos tab on iPhone and iPad. Both apps support confirmed Library selections of 2–500 items. Mac uses the system save panel.

## Capabilities

### New Capabilities

- `photos-save-originals` covers the native export to a destination the person chooses.

## Impact

Client only. Reuse POST /api/photos/v1/downloads and GET /api/photos/v1/downloads/{token}, HTTP RFC 9110, RFC 9457 errors and ZIP64. No REST, SDK module contract or MCP operation changes. Web Photos → Album → Download stays as shipped in #2010. The person uses Photos → Albums → open album → Save ZIP to Files. The existing photos-download design §8 excludes a model-facing stream. photos_list_album_assets lists items only. Track MCP parity with the Files lead and physical and cross-client evidence in #1833. No browser handoff, model credentials, library write, server archive, background transfer or compatibility layer.

Group 3 adds Save ZIP to Files to the Library selection bar for 2–500 accepted items in standalone iOS Photos. It reuses the same confirmation, session checks and cleanup.

Hub members on Mac can save originals from Photos using NSSavePanel. This requires app-wide user-selected file read/write access inside the sandbox. The export only uses one user-confirmed destination and keeps no grant for later use.
