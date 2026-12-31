# Design

## Context

The Music shelf pages `GET /api/music/v1/tracks?sort=title` through the generated Swift client. `listTracks(cursor:limit:q:file:sort:)` already accepts `q`. The server normalises the query and matches a literal title substring, and its cursor is fingerprinted with `q`, so a cursor is only valid for the search that produced it. The Music list uses `MusicTrackCard` and opens `NowPlaying`; Photos, video and their paging stay as they are.

## Decisions

**One committed query value.** `TrackTitleSearch` trims submitted text with `.whitespacesAndNewlines`; blank text becomes the unfiltered value (nil `q`). `Media.page` takes that value for `Listing.tracks` and passes `q` to the existing generated `listTracks` request with `sort: "title"`. The trimmed string is sent unchanged so the server keeps ownership of case and spacing normalization; clearing sends no `q` and keeps title order.

**A small music browser model.** `TrackBrowser` owns items, cursor, committed query, loading, failure and loaded state for the Music shelf. Its `start`, `search`, `clear`, `loadMore` and `retry` methods drive requests through `Media`. Calling search or clear increments a generation, cancels the previous task, resets items, cursor and failure, and starts at the first page. Paging and retry keep the committed query and the current cursor. Every answer checks cancellation, generation and query before changing state, so a late success or failure from an older search cannot replace newer results. 401 and 403 still call `Connection.denied(api)`; other failures keep loaded items and offer retry.

**Local SwiftUI search controls.** `TracksShelf` holds the draft text locally and commits only on TextField submit or the Search button. It shows Clear when there is text or an active query, and clears both the draft and results to the unfiltered list. The empty state distinguishes an empty library from a search with no matches and names the active query. The search field and buttons are native focusable tvOS controls placed above the track grid; no persistent history or defaults are stored. `Library` routes only `.tracks` to `TracksShelf`, leaving the Photos shelf, album grid and video playback untouched. The controls are local to this one screen and follow SwiftUI system styles rather than adding a shared component.

## Risks / Trade-offs

- Cancelling a task may not stop a URL response immediately; the generation and query checks discard its late answer.
- Changing the query resets loaded tracks, which is required because the server cursor is bound to `q`.
- Keeping the browser as view state preserves the current search while returning from Now Playing, but not across app restarts or sign-out.

## Data portability

No database schema, tables, events, migrations or server disk format change. The TV client keeps typed and submitted search text in memory only, with no files, Keychain entries or defaults.

## Contract impact

`server/openapi.json`, the Swift and Dart generated clients and the web SDK are unchanged. The change only uses the existing generated `listTracks` `q` parameter.
