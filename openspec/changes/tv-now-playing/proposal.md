# Now Playing on Apple TV

## Why

Listeners see a video surface for an audio track and lose the cover and credits. Keep them visible during playback and let the remote pause, resume, seek and replay that track.

## What Changes

Use the existing authorized AVPlayer stream. Support bounded skips, replay and cleanup first, then connect a dedicated track screen with the authorized cover from tv-music-artwork. A listener can open Music, select a track, skip ten seconds, replay at the end and stop by pressing Back.

## Capabilities

### Modified Capabilities

- `apple-tv` adds Now Playing for a single track.

## Impact

Apple TV client only. Keep the existing RFC 6750 bearer authorization and RFC 9457 error handling. No REST, MCP, core, module or SDK changes. Queues, background playback and video UI changes are out of scope.
