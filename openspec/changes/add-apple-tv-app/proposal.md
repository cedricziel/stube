## Why

Household members need a phone or computer to show an album or play music on the TV. With a remote they should be able to open a photo, play a video from that album and listen to a track on Apple TV.

## What Changes

Add a read-only tvOS client using existing Photos and Music reads and RFC 6750 bearer tokens. Exclude editing, offline copies, transcoding, Files browsing and new server protocols.

## Capabilities

### New Capabilities

- `apple-tv` — Browse albums and music and play compatible media.

### Modified Capabilities

None.

## Impact

Client only. No core, module, REST or MCP changes.

## Internal distribution

Household testers need a signed build to check focus and playback on Apple TV. Add a manual internal TestFlight upload on main, enforce Xcode 27 on Apple builds and track the Swift and Bundler dependencies with Dependabot. Keep public distribution off.

## Phone sign-in (#2835)

A household member should never type a long secret with the remote. Use the existing RFC 8628 device grant to open the authorized library after phone approval and reconnect after leaving the TV. No new endpoints or tools.

## Remote navigation

Household viewers can see which album is selected and browse its photos without going back to the grid after every still.
