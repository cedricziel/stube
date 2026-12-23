# Design

## Scope and dependencies

The Library is a native Photos app surface backed by the existing Photos API. It does not add a server route, MCP tool or resource, database schema, migration, CloudEvent, SDK authorization rule, or durable client store. (The Photos app has since gained a saved copy of what was shown, from mobile-apps A31; Hub has none.) Every request goes through the generated `stube_api` client and the current account-bound `AccountSession`; the Photos server remains authoritative for visibility and authorization.

The screen reads:

- `GET /api/photos/v1/timeline/buckets` for visible months and counts.
- `GET /api/photos/v1/timeline/buckets/{key}` for the selected month's visible items.
- `GET /api/photos/v1/assets/{id}/thumbnail/thumb?v={thumb_v}` for an authenticated thumbnail.

The matching MCP timeline operations remain unchanged. No second client-side authorization interpretation is introduced. Timeline items follow the Photos timeline's library grant: an asset appears when the active principal has `library` access through the source file, whether or not the asset belongs to an album. Album-only access does not add an asset to this Library.

## Loading, refresh, and retention

Load the bucket list newest month first. Revalidate unconditionally when Library opens, when the app returns to the foreground while Library is active, whenever navigation returns to Library, and on an explicit pull-to-refresh. Do not send or persist conditional validators. For each refresh, increment a refresh generation scoped to the active session. Accept a response only when both its session identity and generation still match.

Replace the in-memory bucket list on each successful `200`, including a smaller or empty list. A month-content `200` replaces the entire item set for that month, including when its body is empty; never append a refresh body to old items. Remove buckets absent from the refreshed list and remove assets absent from a refreshed month. When a bucket or asset disappears, evict its thumbnail bytes and decoded Flutter image-cache entries.

Timeline bucket responses contain complete months and no cursor. Retain at most three whole month bodies at a time: the active month and at most the nearest older and newer month. Keep the bucket index separately so older month headings remain reachable. Evict the farthest month body, pending work, thumbnail bytes, and decoded images when the active month moves. Build dense month contents with a lazy grid over every authorized row; do not truncate a month or request thumbnails for off-screen items. Limit concurrent month requests to three and thumbnail requests to six. Day groups use each item's local capture date and the device locale's date formatting.

Months open one at a time in both directions. Scrolling past the end, or **Older**, opens the older month at its top; scrolling up past the top, or **Newer**, opens the newer month at its end. Each drag opens at most one month, and only after pulling 60 px past the end, because a nudge at the end of a scroll is easy to make by accident. The way past the end counts, not the way to it, and separate drags do not add up. A list that bounces moves less than the finger there, so the finger's way counts on every platform. The same downward pull cannot both refresh and open the newer month, so pull to refresh works only where no newer month can be opened by scrolling: in the newest month and in a month too short to scroll. Opening the app or returning to Library still refreshes from any month. In the Photos app, tapping the Library tab while Library is shown is the short way back: to the top of the month first, then to the newest month. The tab only signals through `PhotosLibraryVisibility`; the Library screen decides what the tap does. Hub has no Library tab.

Because a newer month opens at its end, its heading is out of view. The grid then writes the month's name to `PhotosLibraryMonthTitle`, and the host shows it: Photos under the page title, inside the bar's fixed height (`StubeDestination.subtitle`), Hub in the row with Albums and Search. The name is not a live region, since it changes while scrolling; the grid announces a month once, when it replaces another one.

In Hub, keep bucket items, thumbnail bytes, and decoded images in memory only; do not write them to disk. The Photos app also keeps the months and thumbnails it has shown in the account's session cache, as mobile-apps A31 and `mobile-sync` describe; decoded images stay in memory there too. When the active account changes or access is denied, clear the affected in-memory Library data and rendered images immediately. Ignore late responses and response-body completions after account change, refresh generation change, access loss, bucket eviction, or disposal.

## Navigation and layout

Use the shared `StubeScaffold` and `StubeMediaGrid`. Library is the default destination, Albums is adjacent, and the trailing Account avatar opens the existing account-selection surface and has the accessible name Account. The Library has no search, backup, selection, viewer, upload, or other inactive affordance. A separate later task may reuse the still-preview flow only after mobile-apps 38.1 ships.

At 390dp width, use three square columns with 20dp content insets and 4dp gutters. At 320dp width, use two square columns. Month headings may compact for short available height; day headings remain in normal content flow. Navigation controls stay reachable, and the last visible tile row remains above the app navigation bar and system insets. Use generated tokens for all presentation values; do not alter brand assets or the wording/gate in mobile-apps 38.1.

## State and problem handling

- A successful empty bucket list or empty month shows the empty Library state.
- A disabled Photos module follows the existing `404 urn:stube:problem:not-found` contract and shows a disabled state.
- `403 urn:stube:problem:forbidden` on the bucket list or bucket contents clears this active session's Library and shows a denied state. A thumbnail `403 urn:stube:problem:forbidden` or `404 urn:stube:problem:not-found` removes only that asset and its rendered bytes. Neither path retries an authorization failure or missing asset.
- `404 urn:stube:problem:derivative-unavailable` keeps the authorized asset with a retryable thumbnail state; it never falls back to a preview or original.
- `503 urn:stube:problem:photos:library-too-large` shows a distinct limit state and is not treated as an empty library or generic transient error. `429 urn:stube:problem:rate-limited`, `503 urn:stube:problem:unavailable`, and transient transport failures show the retry state for the failed request. Respect `Retry-After` when supplied.
- A rate-limited thumbnail is the exception. The limit covers the whole app, not one photo, so the thumbnail loader holds every request until the latest `Retry-After`, then reloads what is still on screen. It offers retry only when a photo was refused five times in a row, or when `Retry-After` is missing or longer than a minute. A request that was not sent yet is dropped when its tile leaves the screen, so a fast scroll spends the limit on the photos the person stops at.
- `401 urn:stube:problem:unauthenticated` clears only the active session's in-memory Library and shows the existing reauthentication state. The Library does not call sign-out, revoke credentials, or change another account. Active-account replacement and access loss also clear data and prevent stale responses from restoring it.

Errors use the problem `type`, `title`, and `detail`; no error path infers access from a status alone. RFC 9457 remains the problem format. The screen requests no device photo permission. In Hub it remains online-only; the Photos app shows its saved copy when the server can't be reached.

## Portability and rollback

There is no new data owned by this change and nothing new exported. The Photos app's saved copy (mobile-apps A31) is a cache of server data: signing out deletes it with the account's session cache, and a version without it ignores the files until then. Rolling back removes the Library screen and its client facade; the existing Photos API and stored user data remain unchanged.
