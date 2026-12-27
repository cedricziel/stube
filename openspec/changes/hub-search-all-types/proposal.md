## Why

Hub's household search dropped photo albums and music, so a member could read "No matches" although the search had some (#1832).

## What Changes

- Show photo albums and music tracks, albums and artists, and open them in Hub's Photos and Music.
- Say that other results exist when Hub cannot open them, such as playlists.

## Capabilities

### Modified Capabilities

- `general-app`: household search.

## Impact

General app only. No server, MCP or web change. Playlists stay unopenable until the Music module has a page for one.
