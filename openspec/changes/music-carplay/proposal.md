## Why

Households should be able to play their Stube Music library from the car's display and steering-wheel controls. They should be able to move between the phone and the car without losing their current track, queue, or position.

## What Changes

- Propose a dedicated Stube Music iOS target in the Flutter workspace. A native-capable phone playback session and queue are a prerequisite. This proposal starts from a main branch where the Music player and queue are planned for the web bundle.
- Let a driver browse albums and tracks, start playback, and use system Now Playing with artwork, play/pause, next and previous, and seeking where supported.
- Keep the active queue across connections. When the server is unreachable, play completed downloads already authorized by the phone session. Show an offline state when none are available.

## Capabilities

### New Capabilities

- `music-carplay` provides in-car browsing, playback, controls, and recovery for the active Stube Music household.

### Modified Capabilities

## Impact

This belongs in the Music mobile client. It adds or changes no REST endpoints, MCP tools or resources, server schemas, or events. The app uses the generated Music API client, the mobile OAuth flow (RFC 8252), HTTP Range (RFC 9110), and existing problem details (RFC 9457). Apple CarPlay and MediaPlayer provide the vehicle interface and controls.

Playlist and favourites browsing, search, Siri catalog intents, queue editing, and download management in the car are follow-ups. Video, lyrics, account management in the car, and compatibility adapters are outside scope.

Product approval owns the final bundle ID, signing setup, and authorization to request the CarPlay entitlement. This proposal changes planning files only. The dedicated target and the General alternative are compared in [the design](design.md).
