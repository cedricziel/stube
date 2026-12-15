# Design

## Scope and dependencies

This is a client-only layer on shipped photos-online-library 3.1. The Library still preview (`PhotosLibraryStillPreview`) already owns one preview request, its decoded `MemoryImage`, the paint gate that suppresses stale pixels and semantics, and the ownership signal (`_PhotosLibraryPreviewOwnership`) that closes it on screen, month-body or session change. The viewer keeps those mechanisms and extends the preview from one fixed asset to a moving position inside one accepted month. It adds no server route, MCP surface, schema, event or durable store, and it never calls a rendition other than `preview`.

Seams in shipped code, named so the tasks stay small:

- `PhotosLibraryAcceptedMonth` plus `containsAcceptedItem` and `removeAcceptedItem` in `photos_library_month_loader.dart` already prove an item still belongs to the accepted body. Navigation needs one new read: the still photos of that body in displayed order.
- `_openStillPreview` in `photos_library_screen.dart` builds the route and its `isCurrent`, `onAssetDenied`, `onReauthenticationRequired` and retry-deadline callbacks. These are generalized from "this item" to "the current item", not duplicated.
- `_PhotosLibraryTile` in `photos_library_month_grid.dart` already carries `ValueKey('photos-library-item-${item.id}')`, which locates the tile for the return position and focus.

## Navigation model

The displayed order is the flattened order of the month grid: day groups newest first, items within a day in the server's timeline order. The viewer navigates only still photos (`kind == 'photo'`) in that order, since videos do not open. Previous moves to the entry before the current one in the grid, which is the newer photo; Next moves to the one after. The sequence is the accepted month body as currently retained, read when the viewer opens and re-read through `containsAcceptedItem` before every move. If the Library replaces that body (a revalidation returns a new accepted month), the viewer closes through the existing ownership signal, exactly as 3.1 does. Rebinding to the new body is deferred.

At the first or last still the matching control is absent, not disabled, to follow the Library rule of showing no inactive control. Reaching an edge by a move announces "First photo in this month" or "Last photo in this month" through a live region, and focus moves to the position label so it does not vanish with the control. A month with one still shows neither control.

The position reads "Photo 3 of 42" and counts stills in the retained month; its semantics label adds the month heading so the scope is clear. Next, Previous and Reset are real buttons with accessible names. Swipe is an addition for 1x only; while zoomed, horizontal drags pan.

Crossing months would need the neighbor month's body, a second bounded fetch and a reading of the three-month retention window. It is a listed follow-up, not part of this layer.

## Zoom

The preview is shown in an `InteractiveViewer`-style transform with scale clamped to 1x through 2x of the preview rendition, pinch and double-tap in, double-tap or the Reset button out. The cap is the ceiling of the preview rendition; zooming never triggers a request. Any navigation, retry or ownership change resets the transform before the next image is built. Past-2x original loading belongs to mobile-apps 20.1, which will replace the cap and reuse this pager.

## Bounded fetch and memory

Each move increments the existing generation, cancels the previous `ThumbnailTransfer`, cancels its stream iterator, evicts the previous `MemoryImage` from `PaintingBinding.instance.imageCache`, then issues exactly one request for the new asset. There is no prefetch, so a rapid sequence of moves leaves one request in flight and one decoded entry live. The per-asset retry deadline keyed by account, asset and `thumb_v` is reused: a sibling with a live deadline opens in its rate-limited state without a request. Bytes are held only in the state object and never written to disk.

## Authorization, revocation and stale responses

The current asset follows the 3.1 rules:

- `403 urn:stube:problem:forbidden` or `404 urn:stube:problem:not-found`: clear the bytes and decoded image, quarantine the asset from the retained month with `removeAcceptedItem` (evicting its thumbnail), and show an unavailable notice. The viewer stays open with Back and, when they exist, Previous and Next bound to the remaining neighbors captured at the moment of denial. With none left it shows Back only. The viewer does not auto-advance.
- `404 urn:stube:problem:derivative-unavailable`: keep the asset, show Retry for the same `preview`, fall back to nothing.
- `401 urn:stube:problem:unauthenticated`: use the existing scoped reauthentication path; the viewer closes without signing out.
- Session, account or refresh-generation change and Library access loss: the existing ownership signal retires the viewer immediately (bytes, decoded image, paint and semantics) and pops it.

Every completion, including a stream still being read after the person moved, is checked against the generation, the active session and the accepted body before it can display, cache or announce. A move invalidates the previous generation, so a late body or error for the old asset is discarded.

## Compatibility with photos-online-library 3.1

This layer changes the shipped single preview, so the change is explicit and sits before every implementation task. Task 3.1 and its test `photos_library_preview_offers_only_back` stay unedited here.

- **Changes:** Previous, Next, Reset and the position announcement are added, so `photos_library_preview_offers_only_back` is replaced by `photos_library_preview_offers_back_and_navigation_only_when_siblings_exist`. A 403 or 404 on the current asset no longer pops the route: the viewer stays open on the unavailable notice, because pops would strand the remaining siblings. `photos_library_preview_access_loss_quarantines_only_asset` currently expects "Still preview" to disappear and is amended.
- **Stays:** memory-only, preview-only, denial quarantine from the retained month, the stale-response and ownership rules, and Back with the exact original offset when no navigation happened.
- **Process:** the implementation PR lists both under "Spec amendments"; this change edits no `photos-online-library` file.

## Return position and focus

Back pops the route, so month data, thumbnails and the scroll controller stay retained and no request is made. There are three distinct cases:

1. **No navigation.** The person opened a still, maybe zoomed, and pressed Back without Previous or Next, with the asset still authorized. This is 3.1's behavior and stays: the Library keeps the exact original offset and returns focus to the same source tile (looked up by `photos-library-item-<id>`).
2. **After navigation.** The viewer reports the last-viewed asset id on pop. If that tile is visible at the original offset, nothing scrolls. Otherwise the list scrolls by the minimum needed to reveal it, then requests focus on it. The lazy grid may not have built the tile, so it is located by its position in the displayed order rather than by building every row.
3. **Access lost.** The opened or last-viewed asset was quarantined (403, 404), or the session, account or generation changed, or Library access was lost. The Library restores no focus to that tile, scrolls to nothing, and announces, labels and discloses nothing about it: no metadata, bytes or position. Focus goes to a stable neutral target, the retained month's heading (`photos-library-month-heading`), which the implementation makes focusable. A nearest-sibling target is rejected because it would imply the removed item's position. On session or account change the existing clear and reset rules apply, and no focus target, anchor or announcement from the old session survives.

## Portability and rollback

Nothing is stored, exported or generated. Rolling back removes the viewer and returns the Library to the single preview of 3.1. The existing Photos API and stored user data are unchanged.
