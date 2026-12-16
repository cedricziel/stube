# Proposal

## Why

A person who opens a still from the online Library can look at it and press Back, and nothing else. To see the next photo they must go back, find the tile and tap again. The shipped preview (photos-online-library 3.1) deliberately offers no adjacent navigation and no zoom, and mobile-apps task 20.1 bundles the pager, zoom with the original past 2x, video and Live Photo playback with Range seeking, and an info sheet with a Files link into one task. That task cannot be approved or landed as a still-only layer.

This change is a small, independently approvable layer between the two: an online, memory-only still viewer that lets a signed-in person zoom a Library still, move between its neighbors, and return to the same scrolled place. It adds no server, MCP or authorization surface.

## What Changes

- Add a still viewer opened from the Library still preview, using only the authenticated `preview` rendition (`PhotosApi.getAssetThumbnail`, current `thumb_v`) through the active `AccountSession`.
- Add Previous and Next over the stills of the opened asset's retained month in the order the grid renders, with announced ends and position ("Photo 3 of 42"), so navigation never depends on a gesture. Crossing months is a follow-up.
- Add pinch and double-tap zoom capped at 2x of the preview, with a Reset control shown only while zoomed.
- Bound fetch and memory to one in-flight body, then at most one buffer and decoded entry, with a 429 hold on viewer previews only.
- Keep 3.1's fail-closed rules: bind denial, 401, retry and late discard to the current asset, close on denial, refresh or session change, and focus a safe target. Define the Back cases by one table. Focus restoration is new behavior.
- Add no original, video, motion, Live Photo, info sheet, Files link, sharing, selection, edit, offline storage, server route, MCP or authorization change.

## Size

This proposal exceeds 500 lines (about 630) because it carries the rules of five groups, the 3.1 compatibility table and the check matrix, and its access, focus and return requirements must be approved together to stay consistent; separate approvals would contradict each other. Binding results to the current asset and failing closed on every invalidation ship in group 1, before any control exists. Group 1 lands as a native `gh stack` of six layers (1a.1 to 1a.4, 1b, 1c), a documented exception to one group, one PR. The coordinator approved that structure only (1a.1 → 1a.2 → 1a.3 → 1a.4 → 1b → 1c), not the spec, coding or merge, and size is rechecked before implementation. It is needed because safety needs every layer before the controls and each is safe alone. The rules are stated once in the spec; design and tasks refer to them.

## Relationship to existing changes

photos-online-library 3.1 stays as written; this change builds on it. mobile-apps 20.1 keeps the full viewer: the original past 2x, video and Live Photo with Range seeking, the info sheet and the Files link. The 2x cap is this layer's ceiling and 20.1 replaces it, reusing this pager. Its test `deleted_while_open_moves_to_next` moves on, where this layer closes on 404 `not-found`; 20.1 reconciles that in its own change. No mobile-apps edit is made here.

## Deferred decision

After a typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` on the current asset, the viewer closes, as 3.1 does. Keeping it open on an unavailable state is deferred and is not decided here. Approving it later needs a separate amendment or change that revises the baseline denial, automatic-dismissal focus, covered-viewer and zoom tests and the guide.

## Compatibility with photos-online-library 3.1

Task 3.1 is shipped and `photos-online-library` is not edited. A change of the accepted month-response token (`PhotosLibraryAcceptedMonth`, `isAcceptedMonth`), the refresh generation or the session generation closes the viewer, matching 3.1, with no rebind; sibling quarantine keeps the token. The 3.1 tests, by file, name and group:

| Test | File | Disposition |
| --- | --- | --- |
| `photos_library_still_preview_reuses_album_preview_contract` | `photos_library_preview_test.dart` | Kept |
| `photos_library_preview_back_retains_scroll_and_month_data` | same | Kept for offset and data; focus restoration is new (group 4) |
| `photos_library_preview_access_loss_quarantines_only_asset` | same | Kept |
| `photos_library_preview_late_body_after_back_is_discarded` | same | Kept |
| `photos_library_preview_late_${status}_after_back_is_inert` (401, 403) | same | Kept; group 1 binds the same rule to the current asset |
| `photos_library_preview_is_memory_only` | same | Kept; group 1 adds tighter tests |
| `photos_library_preview_offers_only_back` | same | Replaced in group 2 by `photos_library_preview_offers_back_and_navigation_only_when_siblings_exist` |
| `covered_preview_${status}_removes_only_its_owned_route` (401, 403) | `photos_library_preview_signed_in_test.dart` | Shipped: the 401 and 403 no-move cases, the viewer's own held response only, stay, keep their names and old assertions, and gain the covered proof (no viewer image from retirement to unmount, then unmounted and inactive, never decoded or evicted, the cover's focus). Planned, added in group 1, each removing only the viewer's own route with the cover keeping focus: `unmoved_own_404`, `moved_own_403`, `moved_own_404`, `moved_own_401` (reauthentication status, no quarantine), and the grid cases `unmoved_grid_403` and `moved_grid_403` (a grid thumbnail typed 403, driven through the production grid path, with the decoded image evicted); moved cases hold A and B independently and assert `late_held_response_after_close_is_inert`. A typed grid 404 has no case: the loader classifies it with 403 in one branch |
| `unrelated_month_and_sibling_denial_preserve_preview_then_rendition_loss_hides_first_frame` | same | Amended in group 1 with post-move cases: after moving A to B, an unrelated sibling or month denial or a grid thumbnail 403 on A leaves B open, and a grid thumbnail 403 on B, all driven through the production grid path, closes the viewer with first-frame clearing. The no-move case stays |
| Every other existing preview and signed-in test | both files | Kept unchanged, constructing `PhotosLibraryStillPreview` as before because the new `onAutomaticRetire` is optional with a no-op default: decode and derivative retry, untyped 403 and 404 retry, thumbnail 401, keyed revocation, exact offset, invalidation before build, reparenting, short landscape and live-region errors. Only typed `urn:stube:problem:forbidden` or `not-found` quarantines |
| `preview_retry_after_survives_back_and_reopen`, `preview_retry_after_is_not_read_by_another_account` | same | Kept. The account preview deadline stays per account, asset and `thumb_v`, so it does not span assets: after a 429 on A, Back and a fresh open of B, B is requested and A stays held. The viewer-wide hold lasts one viewer lifetime. Group 1 tests the sequence, forward (A is still held after Back, a fresh open of B and a move B to A) and reverse (B's own 429 holds B across Back and reopen) |
| `session_replacement_retires_preview_before_late_body`, `account_replacement_removes_only_covered_preview_route` | same | Kept (group 1) |

`docs/photos-online-library.md` no longer says "a back button and nothing else" (group 5). Memory-only bytes, the `preview` rendition only, denial quarantine, stale-response rules and the exact Back offset stay; only that offset is shipped in 3.1, and focus restoration is new behavior.

## Spec amendments

Each implementation PR lists its amendments under "Spec amendments": group 1 the covered-route and `unrelated_month_and_sibling_denial…` tests and the optional `onAutomaticRetire` constructor parameter on the shipped `PhotosLibraryStillPreview`, group 2 the `offers_only_back` replacement, group 4 the group 2 control tests for Reset, and group 5 the guide sentence. This proposal edits none of them.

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
