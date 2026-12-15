# Design

The rules live once, in `specs/photos-library-still-navigation/spec.md`; this file records the seams and the reasons behind them. Requirement names are quoted so they can be found.

## Scope and seams

A client-only layer on shipped photos-online-library 3.1. `PhotosLibraryStillPreview` already owns one preview request, its decoded `MemoryImage`, the paint gate that suppresses stale pixels and semantics, and the ownership signal (`_PhotosLibraryPreviewOwnership`). The viewer keeps them and turns "one fixed asset" into "a moving position inside one accepted month". No server route, MCP surface, schema, event or durable store is added, and only the `preview` rendition is called.

- `PhotosLibraryAcceptedMonth`, `containsAcceptedItem`, `containsRendition` and `removeAcceptedItem` (`photos_library_month_loader.dart`) prove an item belongs to the accepted body. Navigation adds one read: the available stills in rendered order, repeated on every move.
- `_openStillPreview` (`photos_library_screen.dart`) builds the route and its `isCurrent`, `onAssetDenied`, `onReauthenticationRequired` and retry callbacks. They are generalized from "this item" to "the current item".
- `_PhotosLibraryTile` carries `ValueKey('photos-library-item-${item.id}')`, which locates the return tile; `photos-library-month-heading` locates the neutral target.

## Navigation order

The grid renders `_groupByLocalDay`, which collects items by local day in first-seen order, so non-adjacent same-day items in the loader body are adjacent on screen. Next and Previous follow the rendered order (newest first), over stills only, since videos do not open. Absent controls follow the Library rule of showing no inactive control. Crossing months needs a neighbor body and the three-month window, so it stays a follow-up.

## Zoom, fetch and the rate-limit hold

Zoom is a clamped 1x to 2x transform of the preview; the cap is that rendition's ceiling, and the original past 2x is mobile-apps 20.1's. Each move increments the generation, cancels the `ThumbnailTransfer` and stream iterator, evicts the `MemoryImage` from `PaintingBinding.instance.imageCache`, then requests once, so a rapid sequence leaves one request in flight. The shipped retry deadline is keyed by account, asset and `thumb_v`; moving would bypass it, so "A rate limit holds every viewer preview request" replaces it with one per-account hold, cleared with the Library's per-account state.

## Authorization causes

The four causes are separate behaviors with separate tests: item quarantine through `removeAcceptedItem` (the viewer stays open; this does not replace the accepted body); a refresh that drops the current id and `thumb_v` (hidden on the first frame, then closed; a refresh that keeps it rebinds); session, account, generation or Library access loss (the ownership signal retires and pops the viewer); and 401 or derivative-unavailable. A result applies only if the generation, the asset id with `thumb_v` and the route identity still match, so a covered route's denial cannot touch the covering route. Neighbors are rechecked on each move, never trusted from open time.

## Compatibility with photos-online-library 3.1

The proposal tables each 3.1 test by name. Previous, Next, Reset and the position are added; the per-asset deadline becomes an account hold; and, pending the user decision in the proposal, a 403 or 404 no longer pops the route. Memory-only, preview-only, denial quarantine, stale-response rules and the exact Back offset stay. Only the scroll offset is shipped behavior; returning focus to the source tile is new. Each implementation PR lists its amendments under "Spec amendments"; no `photos-online-library` file is edited here.

## Return position and focus

Back pops the route, so month data, thumbnails and the scroll controller are retained. The viewer reports the last-viewed authorized asset on pop; the three Back requirements pick the target. Denied A then a successful move to B is "after navigation", targeting B. The lazy grid may not have built the target tile and variable-height day headings may be unmeasured, so the tile is located by its rendered position and the reveal re-runs after layout. A nearest-sibling target for the removed-item case is rejected because it would imply the removed item's position, so focus goes to the month heading, made programmatically focusable but never a tab stop.

## Chrome and focus

The leading "Back to Library" control and "Still preview" title are kept. Control sizes come from the shared tokens and components. System Back and Escape reuse the Back path, so they apply the same return case. A disappearing focused control hands focus to the defined survivor in "Navigation is announced and never depends on a gesture".

## Rollback

Nothing is stored or exported. Removing the viewer returns the Library to the single preview of 3.1.
