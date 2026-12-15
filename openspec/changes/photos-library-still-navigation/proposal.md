# Proposal

## Why

A person who opens a still from the online Library can look at it and press Back, and nothing else. To see the next photo they must go back, find the tile and tap again. The shipped preview (photos-online-library 3.1) deliberately offers no adjacent navigation and no zoom, and mobile-apps task 20.1 bundles the pager, zoom with the original past 2x, video and Live Photo playback with Range seeking, and an info sheet with a Files link into one task. That task cannot be approved or landed as a still-only layer.

This change is a small, independently approvable layer between the two: an online, memory-only still viewer that lets a signed-in person zoom a Library still, move between its neighbors, and return to the same scrolled place. It adds no server, MCP or authorization surface.

## What Changes

- Add a still viewer opened from the Library still preview. It uses only the existing authenticated `preview` rendition (`PhotosApi.getAssetThumbnail`, variant `preview`, current `thumb_v`) through the active account-bound `AccountSession`.
- Add Previous and Next over the displayed order (newest first) of the still photos in the opened asset's retained month body. The ends are announced. Crossing months is a listed follow-up. Swipe works only at 1x, and labeled buttons plus a position announcement ("Photo 3 of 42") mean navigation never depends on a gesture.
- Add pinch and double-tap zoom capped at 2x of the preview rendition, with a labeled Reset control. The viewer never fetches the original. Navigation resets zoom.
- Bound fetch and memory: one preview request in flight, no prefetch, one preview's bytes and one decoded image-cache entry live, nothing written to disk.
- Reuse the 38.1 and 3.1 authorization, revocation and stale-response rules, extended to navigation, and define the Back return position: month data retained with no refetch, the offset unchanged when the last-viewed tile is visible and otherwise the minimal scroll that reveals it, and focus returned to that tile.
- Add no original, video, motion, Live Photo, info sheet, Files link, sharing, selection, edit, offline storage, server route, MCP or authorization change.

## Relationship to existing changes

- photos-online-library 3.1 is shipped and stays as written. This change builds on it and supersedes one of its proofs; see Spec amendments.
- mobile-apps 20.1 keeps the full viewer: the original past 2x, video and Live Photo with Range seeking, the info sheet and the Files link. The 2x cap here is this layer's ceiling, not a statement about 20.1. When 20.1 ships it replaces the cap and reuses this pager, so the two never contradict. This change makes no edit to mobile-apps.

## Compatibility with photos-online-library 3.1

Task 3.1 is shipped and `photos-online-library` is not edited. This change supersedes parts of its proof, named here before any implementation task.

- **What changes:** 3.1's test `photos_library_preview_offers_only_back` asserts "Back and nothing else" and "no adjacent navigation". The viewer adds Previous, Next and Reset, plus a position announcement, so that test is replaced by `photos_library_preview_offers_back_and_navigation_only_when_siblings_exist`. 3.1 also closes the preview when its asset answers 403 or 404 (`photos_library_preview_access_loss_quarantines_only_asset` expects "Still preview" to be gone). The viewer stays open on an unavailable notice so the remaining siblings are reachable, and that test is amended to match. `docs/photos-online-library.md` says the preview has "a back button and nothing else" and is amended in group 3.
- **What stays:** memory-only bytes and decoded images, the `preview` rendition only, denial quarantine from the retained Library, the stale-response and session rules, and Back returning with month data retained, no refetch and the exact original offset when nothing was navigated.

## Spec amendments

Each implementation PR lists the following under "Spec amendments": group 1 amends the two 3.1 tests named above in `clients/apps/photos/test/photos_library_preview_test.dart`; group 3 amends the guide sentence. This proposal edits none of them.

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
