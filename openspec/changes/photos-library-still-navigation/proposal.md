# Proposal

## Why

A person who opens a still from the online Library can look at it and press Back, and nothing else. To see the next photo they must go back, find the tile and tap again. The shipped preview (photos-online-library 3.1) deliberately offers no adjacent navigation and no zoom, and mobile-apps task 20.1 bundles the pager, zoom with the original past 2x, video and Live Photo playback with Range seeking, and an info sheet with a Files link into one task. That task cannot be approved or landed as a still-only layer.

This change is a small, independently approvable layer between the two: an online, memory-only still viewer that lets a signed-in person zoom a Library still, move between its neighbors, and return to the same scrolled place. It adds no server, MCP or authorization surface.

## What Changes

- Add a still viewer opened from the Library still preview, using only the authenticated `preview` rendition (`PhotosApi.getAssetThumbnail`, current `thumb_v`) through the active `AccountSession`.
- Add Previous and Next over the rendered order of the stills in the opened asset's retained month, with announced ends and position ("Photo 3 of 42"), so navigation never depends on a gesture. Crossing months is a follow-up.
- Add pinch and double-tap zoom capped at 2x of the preview, with a Reset control shown only while zoomed.
- Bound fetch and memory to at most one request, buffer and decoded entry, with an account-wide 429 hold.
- Reuse the 38.1 and 3.1 authorization rules for navigation, and define three distinct Back cases. Focus restoration is new behavior.
- Add no original, video, motion, Live Photo, info sheet, Files link, sharing, selection, edit, offline storage, server route, MCP or authorization change.

## Size

This proposal is large (about 480 lines) because its access, focus and return requirements must be approved together to stay consistent; it is not split. The rules are stated once in the spec; design and tasks refer to them.

## Relationship to existing changes

photos-online-library 3.1 stays as written; this change builds on it. mobile-apps 20.1 keeps the full viewer: the original past 2x, video and Live Photo with Range seeking, the info sheet and the Files link. The 2x cap is this layer's ceiling and 20.1 replaces it, reusing this pager. Its test `deleted_while_open_moves_to_next` moves on, where this layer stays put with a notice on 404 `not-found`; 20.1 reconciles that in its own change. No mobile-apps edit is made here.

## Pending user decision

After a 403 or 404 on the current asset, this proposal keeps the viewer open on an unavailable notice, with Back and the remaining available Previous and Next, so the person can continue through the month. The alternative is to close the viewer and return to the Library as 3.1 does. Choosing the alternative removes the unavailable-notice, neighbor-after-denial and Back-from-unavailable requirements and the access-loss test amendment. The stay-open behavior stays until the user decides.

## Compatibility with photos-online-library 3.1

Task 3.1 is shipped and `photos-online-library` is not edited. This change supersedes parts of its proof, named here before any implementation task. Each 3.1 test, by name:

| 3.1 test (`clients/apps/photos/test/photos_library_preview_test.dart`) | Disposition |
| --- | --- |
| `photos_library_still_preview_reuses_album_preview_contract` | Kept: the first request is the same authenticated `preview` call. |
| `photos_library_preview_back_retains_scroll_and_month_data` | Kept for the exact offset and retained data (Back case 1). Returning focus to the source tile is new, not shipped in 3.1. |
| `photos_library_preview_access_loss_quarantines_only_asset` | Amended, pending the user decision: the viewer stays open on the unavailable notice instead of closing. Group 2 lists it. |
| `photos_library_preview_late_body_after_back_is_discarded` | Kept, and extended by a late body after navigation. |
| `photos_library_preview_is_memory_only` | Kept, and tightened to at most one buffer and one decoded entry. |
| `photos_library_preview_offers_only_back` | Replaced by `photos_library_preview_offers_back_and_navigation_only_when_siblings_exist`. Group 1 lists it. |

Besides the table, the 429 hold becomes account-wide instead of per asset, and `docs/photos-online-library.md` no longer says "a back button and nothing else" (group 4). Memory-only bytes, the `preview` rendition only, denial quarantine, stale-response rules and the exact Back offset stay; only that offset is shipped in 3.1, and focus restoration is new behavior.

## Spec amendments

Each implementation PR lists its amendments under "Spec amendments": group 1 the `offers_only_back` replacement and any per-asset deadline test, group 2 the access-loss test, group 4 the guide sentence. This proposal edits none of them.

## Follow-ups

Cross-month navigation.

## Capabilities

### New Capabilities

- `photos-library-still-navigation`: online, memory-only still viewing with adjacent navigation, 2x preview zoom and a stable return position, opened from the Library.

### Modified Capabilities

- None. `photos-online-library` and `mobile-apps` are not edited; the 3.1 proof change is recorded above and made by the implementation PR.

## Impact

- Owner: the Photos app client surface only; not a Photos server-module feature or a core addition.
- Affected area: `clients/apps/photos` (`photos_library_still_preview.dart`, `photos_library_screen.dart`, `photos_library_month_grid.dart`, and a read of the accepted month in `photos_library_month_loader.dart`) and `docs/photos-online-library.md`.
- REST: no endpoint is added or changed. The viewer reads only `GET /api/photos/v1/assets/{id}/thumbnail/preview?v={thumb_v}` through the generated client.
- MCP, schema, CloudEvents, durable data: none. No tool, resource, migration, event or stored client data is introduced.
- Standards: RFC 9457 problem details remain the error contract and are unchanged.
- Non-goals: the original, video and motion playback, info sheet, Files link, sharing, selection, edits, offline storage, prefetch, cross-month navigation, and any change to mobile-apps groups 20, 37 or 38.
- Rollback: remove the viewer. The Library returns to the single still preview of 3.1; no data needs migration.
