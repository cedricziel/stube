# Design

## Context

The Music shelf pages `GET /api/music/v1/tracks?sort=title` through the generated Swift client. `listTracks(cursor:limit:q:file:sort:)` already accepts `q`. The server normalises the query and matches a literal title substring, and its cursor is fingerprinted with `q`, so a cursor is only valid for the search that produced it. The Music list uses `MusicTrackCard` and opens `NowPlaying`; Photos, video and their paging stay as they are.

## Decisions

**One committed query value.** `TrackTitleSearch` trims submitted text with `.whitespacesAndNewlines`; blank text becomes the unfiltered value (nil `q`). `Media.page` takes that value for `Listing.tracks` and passes `q` to the existing generated `listTracks` request with `sort: "title"`. The trimmed string is sent unchanged so the server keeps ownership of case and spacing normalization; clearing sends no `q` and keeps title order.

**A small music browser value.** `TrackBrowser` is a struct that owns items, next cursor, loading, failure and the current `TrackRequest` (number, query and cursor). `search`, `loadMore` and `retry` replace the request, and `TracksShelf` loads it with `.task(id:)`, so SwiftUI cancels the superseded load. A search, including Clear as a blank search, resets items and cursor. Paging and retry keep the query and the cursor of that page. `receive` and `fail` accept only an answer to the current request; the number also rejects a late answer when the same title is searched again. Load more reports the first new track after excluding duplicates, and the shelf focuses it. 401 and 403 still call `Connection.denied(api)`, which removes the signed-in view; other failures keep loaded items and offer retry.

**Local SwiftUI search controls.** `TracksShelf` holds the draft text locally and commits only on TextField submit or the Search button. It shows Clear when there is text or an active query, and clears both the draft and results to the unfiltered list. The empty state distinguishes an empty library from a search with no matches and names the active query. The search field and buttons are native focusable tvOS controls placed above the track grid; no persistent history or defaults are stored. `Library` routes only `.tracks` to `TracksShelf`, leaving the Photos shelf, album grid and video playback untouched. The controls are local to this one screen and follow SwiftUI system styles rather than adding a shared component.

## Risks / Trade-offs

- Cancelling a task may not stop a URL response immediately; comparing its request with the current one discards its late answer.
- Changing the query resets loaded tracks, which is required because the server cursor is bound to `q`.
- Keeping the browser as view state preserves the current search while returning from Now Playing, but not across app restarts or sign-out.

## Data portability

No database schema, tables, events, migrations or server disk format change. The TV client keeps typed and submitted search text in memory only, with no files, Keychain entries or defaults.

## Contract impact

`server/openapi.json`, the Swift and Dart generated clients and the web SDK are unchanged. The change only uses the existing generated `listTracks` `q` parameter.
