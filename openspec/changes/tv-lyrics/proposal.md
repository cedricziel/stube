# Lyrics on Apple TV

## Why

People in the living room want to sing along, and the TV is the screen everyone can read. Today they look the words up on a phone, although the music file already holds them.

## What Changes

Now Playing offers **Lyrics** when the track has them. Timed lyrics follow the music. Other lyrics scroll with the remote.

## Capabilities

### Modified Capabilities

- `apple-tv` adds lyrics to Now Playing.

## Impact

Apple TV client and one more read in the generated Swift client. The Music lyrics route and the `music:read` scope exist already. No REST, MCP, core or module changes. Lyrics from outside sources and editing are out of scope.
