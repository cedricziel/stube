# Music albums on Apple TV

## Why

Music on the TV plays one track and stops. Someone listening in the living room must pick up the remote every few minutes, and cannot browse by album cover or artist.

## What Changes

Open Music on albums. Show an album's tracks and play them in order, with next and previous on Now Playing. Then add artists, and keep the music playing while someone looks at photos. A listener can open Music, choose a cover, press Play and hear the whole album.

## Capabilities

### Modified Capabilities

- `apple-tv` adds album and artist browsing and playback in album order.

## Impact

Apple TV client and more reads in the generated Swift client. The Music REST routes and the `music:read` scope exist already. No REST, MCP, core or module changes. Queue editing, shuffle, repeat, playlists and playback after leaving the app are out of scope.
