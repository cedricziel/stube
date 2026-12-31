# Proposal

## Why

Households using Stube TV see text-only cards in the Music list. They cannot tell albums apart by cover, and the album title is missing beside the track and artist. The server already serves an authorized JPEG cover through `GET /api/music/v1/artwork/{id}` with RFC 6750 bearer tokens and RFC 9457 problems.

## What Changes

- Expose the existing `getMusicArtwork` operation in the generated Swift client (`clients/tools/stube_api_gen/lib/src/swift.dart`) and regenerate with `make api-client`.
- Extend the Apple TV `Media` layer so a track entry carries its album title and cover artwork ID, and reads artwork by full global ID at size 600.
- Add one reusable tvOS Music artwork/track view showing cover, title, artist and album, and use it as the existing Music `NavigationLink` label without changing track order, scopes, paging or AVKit playback.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `apple-tv`: the Music list shows authorized album cover artwork, track title, artist and album title.

## Standard

The client keeps the existing OpenAPI 3.1 generated request path, RFC 6750 bearer authorization and RFC 9457 problem handling. No new protocol or endpoint is added.

## Impact

- **Who benefits:** household members browsing Music on Apple TV.
- **Friction today:** track cards are plain text with no artwork or album title.
- **Smallest outcome:** the Music list shows each track's authorized album cover, title, artist and album.
- **Observable proof:** a signed tvOS simulator build shows the new card using the existing artwork endpoint, and `MediaTests` prove the track metadata, artwork request, token, ID validation and 401/403 denial.
- **Owner:** Apple TV client only. No core, module, server, REST, MCP, schema, event or OpenAPI change.

## Non-goals

- Changing server artwork generation, visibility rules, ETags, caching headers or sizes.
- New Music album browsing, search, sorting or pagination behaviour on Apple TV.
- Playback changes or moving streaming out of AVKit.
