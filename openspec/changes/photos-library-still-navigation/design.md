# Design

The rules live once, in `specs/photos-library-still-navigation/spec.md`; this file records the seams, the layering and the Back target table. Requirement names are quoted so they can be found.

## Scope and seams

A client-only layer on shipped photos-online-library 3.1. `PhotosLibraryStillPreview` already owns one preview request, its decoded `MemoryImage`, the paint gate that suppresses stale pixels and semantics, and the ownership signal (`_PhotosLibraryPreviewOwnership`). The viewer keeps them and turns "one fixed asset" into "a moving position inside one accepted month". No server route, MCP surface, schema, event or durable store is added, and only the `preview` rendition is called.

- `PhotosLibraryAcceptedMonth`, `containsAcceptedItem` and `removeAcceptedItem` (`photos_library_month_loader.dart`) prove an item belongs to the accepted body. Navigation adds one read, the available stills in rendered order, repeated on every sibling removal.
- `_openStillPreview` (`photos_library_screen.dart`) builds the route and its `isCurrent`, `onAssetDenied`, `onReauthenticationRequired` and retry callbacks. They are generalized from "this item" to "the current item".
- `_PhotosLibraryTile` carries `ValueKey('photos-library-item-${item.id}')`, which locates the return tile; `photos-library-month-heading` locates the safe target.

## Layering

Group 1 gives the viewer a current-asset slot and binds the ownership guard, denial, 401 and retry callbacks, late-result discard, eviction on a move, the zero-completed-entries rule and the cross-asset 429 hold to it, driven by a test-only move seam with no visible control. Group 2 exposes Previous and Next, so the controls never exist in a group that lacks those protections. 3.1's close-on-denial stays throughout. The stay-open unavailable state is the pending group 6, required by no other group.

## Navigation order

The grid renders `_groupByLocalDay`, which collects items by local day in first-seen order, so non-adjacent same-day items in the loader body are adjacent on screen. The rendered grouping is authoritative; Next and Previous follow it, over stills only, since videos do not open. Absent controls follow the Library rule of showing no inactive control. Crossing months needs a neighbor body and the three-month window, so it stays a follow-up.

## Zoom, fetch and the rate-limit hold

Zoom is a clamped 1x to 2x transform of the preview; the original past 2x is mobile-apps 20.1's. Each move increments the generation, cancels the `ThumbnailTransfer` and stream iterator and evicts the `MemoryImage` from `PaintingBinding.instance.imageCache` before requesting once, so while loading only the in-flight body is live.

Checked by reading the code: the Library screen's `_retryNotBefore` covers bucket and month requests, the thumbnail loader's `retryAt` covers one asset's thumbnail, and `_previewRetryDeadlines` (key: account, asset and `thumb_v`) covers preview requests of one asset. No account-bound deadline spans previews across assets, so "A rate limit holds viewer preview requests" widens `_previewRetryDeadlines` to one entry per account for viewer previews only, cleared with the Library's per-account state, and adds no cross-surface infrastructure.

## Authorization causes

3.1's close on denial stays. Only typed `forbidden` or `not-found` quarantines; untyped 403 and 404 keep their retry behavior. An external quarantine of the current item, such as a grid thumbnail 403 or 404, clears bytes, decoded entry, paint and semantics on that frame, invalidates callbacks and closes the viewer. If another route covers the viewer, only the viewer's own route is removed and the covering route keeps focus.

Body invalidation means the accepted month-response token: `PhotosLibraryAcceptedMonth` stops being accepted by `isAcceptedMonth` (`photos_library_month_loader.dart`), not a list or object identity. `removeAcceptedItem` keeps the token, so sibling quarantine does not close the viewer; a change of the token, the refresh generation or the session generation does, with no rebind. A session change always clears and resets the Library; a refresh does not. A result applies only if the generation, asset and route still match.

## Compatibility with photos-online-library 3.1

The proposal tables each 3.1 test by file, name and group. Token, refresh and session changes close the viewer, matching 3.1, with no rebind. Only the exact scroll offset is shipped behavior on Back; focus on the source tile is new. The stay-open decision stays pending.

## Back target table

The currently shown item decides, whatever happened earlier.

| Currently shown item | Back or dismissal target |
| --- | --- |
| Authorized, no Previous or Next used (zoomed or not) | The source tile at the exact original offset (case 1) |
| Authorized after moves, including after the grid quarantined a sibling | The last-viewed tile, offset kept if visible, else nearest edge within 1dp (case 2) |
| Authorized but loading, rate-limit held or derivative-unavailable | Its tile, by case 1 or 2 |
| Unavailable, shown only in the pending group 6 stay-open state | The month heading, else the Library status or heading; overrides any earlier success |
| Dismissed without Back by session, account, access, refresh-generation or quarantine change, or a 401 | Once, if the viewer is the top route: the month heading if still in the accepted body and authorized, else the status or heading region (the reauthentication status for a 401); never a tile, and no later re-focus |

## Return reveal

Back pops the route, so month data, thumbnails and the scroll controller are retained. The lazy grid may not have built the target tile and variable-height day headings may be unmeasured, so the tile is located by its rendered position and the reveal re-runs after layout for at most two passes. A pass is cancelled when the target or month is invalidated, and the Library falls back to the safe target, which is kept if visible and otherwise scrolled into view minimally. The reveal may issue the normal first thumbnail request for every newly visible uncached tile, row-mates included, and reloads nothing retained. A nearest-sibling target for a removed item is rejected because it would imply that item's position.

## Chrome and focus

The leading "Back to Library" control and "Still preview" title are kept. Control sizes use `tokens.targetMin` and `tokens.touchTarget`. System Back and Escape reuse the Back path. One focus rule: only when the control that disappears had focus, focus goes to the surviving opposite control, else the position label or status; a swipe never moves focus. The position label and the month heading are programmatically focusable but never tab stops.

## Rollback

Nothing is stored or exported. Removing the viewer returns the Library to the single preview of 3.1.
