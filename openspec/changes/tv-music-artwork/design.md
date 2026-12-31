# Design

## Context

`GET /api/music/v1/artwork/{id}` accepts the artwork's full global ID (`stube:music:artwork:<uuid>`), an optional `size` query and `If-None-Match`, requires `music:read`, answers a metadata-free JPEG with a strong ETag, and returns 401/403 problems or 404 when absent or invisible. `TrackSummary.album` already carries `title` and the caller-visible `artwork` ID.

## Decisions

**Generated client only.** Add `getMusicArtwork` to the Swift operation allow-list in `stube_api_gen`; the generator emits a binary request function with no typed JSON read. Regenerate with `make api-client`; never hand-edit generated Swift.

**Media carries the track presentation fields.** `Entry` gains `album` and `artwork`; `Entry.init(_ track:)` maps them from `TrackSummary.album` while keeping title, artists and order unchanged. `Route.artwork` validates the full `stube:music:artwork:` ID and requests size 600 through the existing authenticated `StubeClient`. `Media.read` keeps mapping 401 and 403 to `MediaError.denied` and other failures to `MediaError.unavailable`.

**One reusable tvOS view.** `MusicTrackCard` in its own `#if os(tvOS)` file renders a square cover placeholder or loaded cover, title, artists and album title. It reads artwork through `Media`, reports denial through `Connection.denied(api)` like Photos previews, and shows a music-note placeholder for missing or failed artwork. `TV.swift` changes only the existing Music `NavigationLink` label to use it.

## Risks / Trade-offs

Cover loading follows the existing per-cell task model and reuses no shared image cache beyond view state. A missing or unauthorized cover falls back without dropping the rest of the list; 401/403 still ends the shared session. No speculative prefetch or retry loop is added.

## Data portability

No database schema, tables, events, migrations or server disk format change. The client reads existing JPEG artwork responses into memory only.

## Contract impact

`server/openapi.json` and the Dart client are unchanged. The generated Swift client gains one additive read-only request function.
