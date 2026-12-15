# Design

The rules live once, in `specs/photos-library-still-navigation/spec.md`; this file records the seams, the layering and the Back target table. Requirement names are quoted so they can be found.

## Scope and seams

A client-only layer on shipped photos-online-library 3.1. `PhotosLibraryStillPreview` already owns one preview request, its decoded `MemoryImage`, the paint gate that suppresses stale pixels and semantics, and the ownership signal (`_PhotosLibraryPreviewOwnership`). The viewer keeps them and turns "one fixed asset" into "a moving position inside one accepted month". No server route, MCP surface, schema, event or durable store is added, and only the `preview` rendition is called.

- `PhotosLibraryAcceptedMonth`, `containsAcceptedItem` and `removeAcceptedItem` (`photos_library_month_loader.dart`) prove an item belongs to the accepted body. Navigation adds one read, the available stills in rendered order, repeated on every sibling removal.
- `_openStillPreview` (`photos_library_screen.dart`) builds the route and its `isCurrent`, `onAssetDenied`, `onReauthenticationRequired` and retry callbacks. They are generalized from "this item" to "the current item".
- `_PhotosLibraryTile` carries `ValueKey('photos-library-item-${item.id}')`, which locates the return tile; `photos-library-month-heading` locates the safe target.

## Layering

Group 1 gives the viewer a current-asset slot and enforces every invalidation before any control exists: the ownership guard, denial, 401 and retry callbacks, late-result discard, eviction on a move, zero completed entries, the cross-asset 429 hold, and fail-closed refresh, token, session, access-loss and external-quarantine handling. Group 2 only exposes Previous, Next and swipe, which all call the one move path group 1 tests. Group 3 adds only the focus target after an automatic dismissal and its one announcement. 3.1's close-on-denial stays. The group 1 stack 1a, 1b, 1c is a documented exception to one group, one PR. The coordinator approved that structure only, not the spec, coding or merge, and size is rechecked before implementation.

**Seam (read from the code).** `_openStillPreview` (`photos_library_screen.dart:2109`) builds each route with closures that capture one fixed `item`, the accepted month token, the refresh generation (`_loadGeneration`), the session, and the per-account `_previewRetryDeadlines` (line 155, key from lines 2089-2096). A widget-only host with fake callbacks cannot exercise those, and the screen state is private, so a method on it cannot be `@visibleForTesting`. Group 1 therefore adds a per-route state object that holds the CURRENT item in place of the fixed one, and a public `@visibleForTesting` `PhotosLibraryStillPreviewDriver` injected through the `PhotosLibraryScreen` constructor like the existing `createPreviewClient` and `now` seams (lines 94-95). Its `debugMoveStillPreview(direction)` calls exactly the move path the controls call in group 2. `PhotosLibraryStillPreview` reads `widget.item` only at `photos_library_still_preview.dart:270,272`, and its `didUpdateWidget` (line 238) never reloads, so a move rebuilds it with the new item, bumps the generation, cancels the transfer, evicts the image and loads once. Production callbacks and stale-result guards bind to the request identity: session, refresh generation, accepted token, asset id with `thumb_v`, and route.

**Check matrix.** Next, Previous and swipe all call that one move path, so each invalidation is enforced and tested in group 1 before group 2 exists. W is a widget test with fake callbacks, which moves by rebuilding with a new `item`; S is a screen test, which first moves A to B with `debugMoveStillPreview`, except the Back-and-reopen row. Files are those named by tasks 1.1 to 1.3, under `clients/apps/photos/test/`.

| Invalidation after a move A to B | Layer | File | Group 1 test |
| --- | --- | --- | --- |
| Refresh generation | S | `photos_library_still_navigation_session_test.dart` | `photos_library_still_refresh_generation_change_closes_viewer_first_frame`, `photos_library_still_refresh_drops_b_after_navigation_closes_viewer` |
| Session generation | S | same | `photos_library_still_session_change_is_distinct_from_refresh`, `photos_library_still_late_results_after_session_change_are_discarded` |
| Accepted-token replacement | S | same | `photos_library_still_accepted_token_change_closes_but_sibling_quarantine_does_not` |
| Library access loss | S | same | `photos_library_still_library_access_loss_clears_and_closes_first_frame` |
| 401 | S | `photos_library_still_navigation_ownership_test.dart` | `photos_library_still_unauthenticated_after_navigation_closes_without_signing_out` |
| Late typed 403 or 404 for A | S | same | `photos_library_still_driver_move_then_late_typed_${status}_for_a_is_inert_for_b` (403, 404) |
| Stale callback | W | same | `photos_library_still_late_errors_after_navigation_are_inert` |
| Unrelated sibling or month denial, or grid thumbnail 403 quarantines A (i) | S | `photos_library_preview_signed_in_test.dart` | amended `unrelated_month_and_sibling_denial_preserve_preview_then_rendition_loss_hides_first_frame`, post-move case |
| Grid thumbnail 403 quarantines B (ii) | S | same | same test, post-move case; the no-move case stays |
| Covered viewer, own held typed 403 or 404 (iii-a) | S | same | amended `covered_preview_${status}_removes_only_its_owned_route`: shipped `403` (no move) stays and also also asserts the covered proof in "Proving it"; planned `unmoved_own_404`, `moved_own_403`, `moved_own_404` quarantine the current asset, with `late_held_response_after_close_is_inert` |
| Covered viewer, own 401 (iii-b) | S | same | same test: shipped `401` (no move) stays; planned `moved_own_401`: reauthentication status, no quarantine, no sign-out |
| Covered viewer, grid thumbnail typed 403 on the current asset (iii-c) | S | same | same test, planned `unmoved_grid_403` and `moved_grid_403`: quarantine the current asset and evict its decoded image; a grid typed 404 has no case because `photos_library_thumbnail_loader.dart:509-510` classifies `forbidden` and `not-found` in one branch and the fake sets status codes only |
| Late 429 for A | S | `photos_library_still_navigation_fetch_test.dart` | `photos_library_still_driver_move_then_late_429_for_a_does_not_hold_b` |
| 429 hold after a move | S | same | `photos_library_still_429_holds_viewer_preview_requests_until_retry_after`: rate-limited state shown, zero requests for B before the deadline, exactly one after |
| Per-asset deadline across viewer lifetimes, forward: 429 on A, Back, fresh open of B, move B to A | S | same | extended `photos_library_still_429_on_a_then_back_then_fresh_open_of_b_requests_b_while_a_stays_held`: B is requested; for A the rate-limited state is shown, zero requests are made before A's deadline and exactly one after |
| Per-asset deadline, reverse: move A to B, B's own 429, Back, reopen B | S | same | `photos_library_still_move_then_b_429_then_back_and_reopen_b_stays_held`: for B the rate-limited state is shown, zero requests are made before B's deadline and exactly one after |

**Production grid path.** Rows (i), (ii) and (iii-c) drive the real route a grid denial takes, as `photos_library_preview_signed_in_test.dart` already does for a sibling: the test client's `thumbnailStatuses[localId] = 403` answers a thumbnail, `thumbnailLoader.reset(accountKey:, fetch:)` then `thumbnailLoader.demand(item, scope: accepted, ownerGeneration: n)` fetches it, and the screen's thumbnail outcome handler reaches `removeAcceptedItem` (`photos_library_screen.dart:401`). A direct `removeAcceptedItem(accepted, item)`, which that file uses today for the current item, is not the only proof. These stay distinct from the viewer's own held response, rows (iii-a) and (iii-b).
A late result for a superseded request is discarded before `onAssetDenied` runs (`photos_library_still_preview.dart:293-294`), so in 3.1, and here, a late typed 403 for A does not quarantine A; the grid learns of it from its own thumbnail or a refresh. **Own 403 and own 404 are one code path**: `photos_library_still_preview.dart:314-315` tests `problem.type == 'urn:stube:problem:forbidden' || problem.type == 'urn:stube:problem:not-found'` in one branch that calls `onAssetDenied`; the explicit 404 cases still run, so the equivalence is tested rather than assumed. The no-move cases of the same test stay, so each of the own response (typed 403 or 401) and the grid is tested with and without a move.
**Timing of a dismissal (read from `photos_library_still_preview.dart`).** `_retirePreview` is synchronous: it bumps the generation, cancels the transfer, drops and evicts the image, revokes the paint gate and rebuilds the viewer to an empty box, now or post-frame inside `persistentCallbacks`, and evicts again post-frame. Privacy therefore holds from retirement, not from removal or unmount. The viewer's own typed 403 or 404 retires, calls `onAssetDenied`, then `_dismissOwnedRoute`; its 401 retires, calls `onReauthenticationRequired`, then `_dismissOwnedRoute`. A grid or other external revocation retires at once and removes the route one post-frame later (`_retireAndDismiss`). `_dismissOwnedRoute` pops a current route, a transition (`allowSnapshotting: false`) after which the viewer unmounts, and calls `removeRoute` on a covered one, with no transition, so it unmounts at the next pump. The Library's reauthentication state comes from `_handleThumbnailReauthentication`, whose body has no `await`, so its live region is built on the next frame; any token delay precedes the viewer's 401 branch.
**Proving it.** Each case, shipped or planned, checks every frame from retirement to unmount for no viewer `Image` or `RawImage`, with `skipOffstage: false` finders scoped by `find.descendant(of: viewerElement, ...)`. Held cases deliver no body, so no `Image` is built and no cache key for that preview exists; the test asserts both directly and never through a global `imageCache` count. Grid cases assert, before the cover is pushed, the loaded image and its cache key, then that the key is evicted at retirement. Held responses are delivered as `photos_library_preview_signed_in_test.dart:1395-1405` does (`tester.idle()` plus a `runAsync` delay loop until the in-flight count drops), never with `pumpAndSettle` or a trailing pump that consumes the evidence, and assertions run before the next pump. Sequence: retirement, the first frame with no image, `didRemove` seen by the navigator observer (covered: at once; own denial uncovered: when the pop transition ends; grid: one frame after retirement, then either), one pump, then `BuildContext.mounted` and `Route.isActive` (`framework.dart`, `navigator.dart`) are false. An offstage route is excluded from semantics even with `skipOffstage: false`, so no semantics finder is used under a cover, and `_previewPaintSuppressed` only uncovered. The test cover holds one `autofocus` control and asserts its `hasPrimaryFocus` (`focus_manager.dart`) through the dismissal and every frame until the cover pops.
**Stale focus.** The route scope remembers focused children, and `_routeSetState` calls `setFirstFocus` when the Library route becomes current again (`routes.dart:1165-1168`), restoring them. `setFirstFocus(neutralScope)` is rejected: with no focus it calls `_setAsFocusedChildForScope`, which pushes the scope onto every ancestor's history up to the root (`focus_manager.dart:1215-1237`) and could rank the Library above a present cover, and `unfocus` on an inactive node is ineffective. Instead the Library wraps only its tile grid, inside the scroll view so the offset survives, in a nested `FocusScope` keyed by a dismissal epoch; the heading, status and reauthentication controls stay outside, and every tile focus node must live under it. Closing the viewer without Back bumps the epoch, the old scope is disposed, and `_removeChild` (`focus_manager.dart:1012-1026`) drops it from the route scope's history without requesting focus or touching an ancestor, so a cover's focus is untouched and restoration falls to a non-tile entry or the route scope. The framework restoring focus is allowed in every state; an app focus move to the safe target with an announcement happens only in states 1 and 3. Single cover C: the viewer is retired and removed, the epoch bumps, C keeps focus, and C's pop is the eligible moment (state 3). Covers C1 then C2: popping C2 is the eligible moment with C1 still on top (state 4, nothing now or later), and at C1's pop the framework restores a non-tile entry. No frame from dismissal through the final pop has focus on A, B or the source tile, with or without a refresh retaining them.
**Announcements.** `WidgetTester.takeAnnouncements` (`flutter_test/lib/src/binding.dart`) counts explicit announcements: "Preview closed" is one, a 401 yields none. Every 401 case, moved or not, direct or after a cover, calls `tester.ensureSemantics()`, pumps until the reauthentication state is built, then `expectLiveNotice(tester, 'Sign in again to view your library.')` (`test/support/app_fixture.dart`: one node, live region), and asserts no such node while covered. After removal the Library owns the announcement; the viewer announces nothing.

## Navigation order

The grid renders `_groupByLocalDay`, which collects items by local day in first-seen order, so non-adjacent same-day items in the loader body are adjacent on screen. The rendered grouping is authoritative; Next and Previous follow it, over stills only, since videos do not open. Absent controls follow the Library rule of showing no inactive control. Crossing months needs a neighbor body and the three-month window, so it stays a follow-up.

## Zoom, fetch and the rate-limit hold

Zoom is a clamped 1x to 2x transform of the preview; the original past 2x is mobile-apps 20.1's. Each move increments the generation, cancels the `ThumbnailTransfer` and stream iterator and evicts the `MemoryImage` from `PaintingBinding.instance.imageCache` before requesting once, so while loading only the in-flight body is live.

Checked by reading the code: the Library screen's `_retryNotBefore` covers bucket and month requests, the thumbnail loader's `retryAt` covers one asset's thumbnail, and `_previewRetryDeadlines` (key: account, asset and `thumb_v`) covers preview requests of one asset. No account-bound deadline spans previews across assets, so "A rate limit holds viewer preview requests" adds a hold in the per-route state that lasts one viewer lifetime. `_previewRetryDeadlines` stays per account, asset and `thumb_v`, still survives Back and reopen of the same asset, and a fresh open of another asset after Back is requested normally. Both limits apply and the stricter wins: after a 429 on A, Back, a fresh open of B and a move back to A before A's deadline, A stays held by its own key; and a 429 on B after a move writes B's key, so Back and reopen of B stay held. No cross-surface infrastructure is added.

## Authorization causes

3.1's close on denial stays. Only a typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` quarantines; untyped 403 and 404 keep their retry behavior. An external quarantine of the current item, such as a grid thumbnail 403 or 404, clears bytes, decoded entry, paint and semantics on that frame, invalidates callbacks and closes the viewer. If another route covers the viewer, only the viewer's own route is removed and the covering route keeps focus.

Body invalidation means the accepted month-response token: `PhotosLibraryAcceptedMonth` stops being accepted by `isAcceptedMonth` (`photos_library_month_loader.dart`), not a list or object identity. `removeAcceptedItem` keeps the token, so sibling quarantine does not close the viewer; a change of the token, the refresh generation or the session generation does, with no rebind. A session change always clears and resets the Library; a refresh does not. A result applies only if the generation, asset and route still match.

## Compatibility with photos-online-library 3.1

The proposal tables each 3.1 test by file, name and group. Token, refresh and session changes close the viewer, matching 3.1, with no rebind. Only the exact scroll offset is shipped behavior on Back; focus on the source tile is new. Stay-open is a deferred decision, below.

## Back target table

A valid Library is mounted, not disposed, and in the current session, including its reset and reauthentication states. The currently shown item decides, whatever happened earlier.

| Currently shown item | Back or dismissal target |
| --- | --- |
| Authorized, no successful Previous, Next or swipe move (zoomed or not) | The source tile at the exact original offset (case 1) |
| Authorized after moves, including after the grid quarantined a sibling | The last-viewed tile, offset kept if visible, else nearest edge within 1dp (case 2) |
| Authorized but loading, rate-limit held or derivative-unavailable | Its tile, by case 1 or 2 |
| Dismissed without Back by session, account, access, refresh-generation, accepted-token or quarantine change, or a 401 | The safe target of the spec, with or without an earlier move, never any tile, including A or B, and never the last-viewed tile, even after a refresh that retains the tile; when and whether, see the table below |

Automatic dismissal has four states, each with exactly one outcome. The eligible moment is the viewer closing with no route above it, or the pop of the route that covered it, evaluated once.

| State | Focus | Announcement | Route change |
| --- | --- | --- | --- |
| 1 Uncovered at dismissal, Library valid | Safe target, once | One: "Preview closed", or for a 401 only the reauthentication live region | Viewer's route removed |
| 2 Covered, awaiting the pop | Cover keeps focus | None | Only the viewer's own route removed |
| 3 Cover popped, Library valid and top | Then-current safe target, once | One at the pop, same rule as state 1 | The cover is popped by the person |
| 4 At the eligible moment the Library is invalid or disposed, or another route is still on top | None, now or later | None | None beyond the dismissal itself |

Every WHEN of the spec maps to one row: the denial, 401, session, refresh, token and access scenarios close the viewer, and the two dismissal requirements decide the rest; "An uncovered dismissal" is 1, "A covered dismissal awaits the pop" is 2, "The cover pops onto a valid, top Library" is 3, and the two "no focus moves" scenarios are 4. A pop that leaves another route on top ends the eligibility, which is state 4 by design, so a later pop of that route moves nothing and the route on top keeps focus.

## Return reveal

Back pops the route, so month data, thumbnails and the scroll controller are retained. The lazy grid may not have built the target tile and variable-height day headings may be unmeasured, so the tile is located by its rendered position and the reveal re-runs after layout for at most two passes. A pass is cancelled when the target or month is invalidated, and the Library falls back to the safe target, which is kept if visible and otherwise scrolled into view minimally. The reveal hands the existing thumbnail loader the normal first demand for every newly visible, uncached, eligible tile, row-mates included; the loader keeps its six-in-flight bound, per-asset retry and failure deadlines and the reauthentication state, and nothing retained reloads. A nearest-sibling target for a removed item is rejected because it would imply that item's position.

## Chrome and focus

The leading "Back to Library" control and "Still preview" title are kept. Control sizes use `tokens.targetMin` and `tokens.touchTarget`. System Back and Escape reuse the Back path. One focus rule: only when the control that disappears had focus, focus goes to the surviving opposite control, else the position label or status; a swipe never moves focus except through that rule. The position label and the month heading are programmatically focusable but never tab stops.

## Deferred decision

Keeping the viewer open on an unavailable state after a denial is not part of this change. Approving it later needs a separate amendment or change that revises the baseline denial, automatic-dismissal focus, covered-viewer and zoom tests and the guide.

## Rollback

Nothing is stored or exported. Removing the viewer returns the Library to the single preview of 3.1.
