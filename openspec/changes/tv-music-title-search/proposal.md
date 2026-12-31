# Search Music by title on Apple TV

## Why

Listeners with large Music libraries must page through every track to find one. The server already supports literal title-substring filtering and stable cursor paging through `GET /api/music/v1/tracks?q=`, and the generated Swift client already exposes `q`.

## What Changes

- Add a title search field to the Apple TV Music shelf that keeps typing local until the viewer submits it.
- Send the trimmed submitted text as the existing `listTracks` `q` parameter with title sort, and keep it on cursor paging and retry.
- Reset results and cursor for each new search or explicit Clear, ignore late answers from superseded searches, and return to the unfiltered title order when cleared.
- Show a useful empty state for a search with no matches and keep the search field, Search and Clear reachable with the remote.

## Capabilities

### Modified Capabilities

- `apple-tv`: searching the Music track list by title.

## Standard

Uses the existing OpenAPI 3.1 generated Swift request for `GET /api/music/v1/tracks`, its RFC 6750 bearer authorization and RFC 9457 problem handling. No protocol, endpoint or server behavior changes.

## Impact

- **Who benefits:** household members browsing Music on Apple TV.
- **Friction today:** finding a track means paging through the whole title-sorted library.
- **Smallest outcome:** the viewer opens Music, enters part of a title, submits, opens a matching track and can clear back to all tracks.
- **Observable proof:** focused `MediaTests` prove trimmed `q` requests, unfiltered clear, paging/retry keeping the query, reset on new searches, stale result isolation and 401/403 denial; the signed tvOS build shows remote search, empty state and clear.
- **Owner:** Apple TV client only. No core, module, server, REST, MCP, schema, event, OpenAPI or generated client change.

## Non-goals

- Server-side search changes, fuzzy matching, searching albums, artists or lyrics, or client-side filtering of loaded pages.
- Search history, saved searches or any persistent local state.
- Changing Photos, video, Now Playing, playback or authorization behavior.
