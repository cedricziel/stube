# Shuffled photo show on Apple TV

## Why

At a party or on a quiet evening, people want their photos on the TV without holding the remote. The slideshow stops at the last loaded photo, always runs in the same order, and the Apple TV screen saver can cover it.

## What Changes

Add **Shuffle** to an album and a month. It shows all their photos in random order and starts over at the end, until someone goes back. Music that is already on keeps playing. The screen saver waits while a slideshow runs.

## Capabilities

### Modified Capabilities

- `apple-tv` adds a shuffled show and keeps the screen on during slideshows.

## Impact

Apple TV client only. It uses the existing album and timeline reads. No REST, MCP, core or module changes. Transitions, timing choices and shows across albums are out of scope.
