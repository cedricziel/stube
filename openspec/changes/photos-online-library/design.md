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

Timeline bucket responses contain complete months and no cursor. Keep the bodies of the months in view and of the nearest month on each side, and of each month with a selected or open photo. Keep the bucket index separately, so every month has its place in the list. Drop a month body that falls outside that window with its pending work, thumbnail bytes, and decoded images. Keep thumbnail bytes for at most 600 tiles, least recently shown dropped first, so one dense month cannot grow without bound. Build dense month contents with a lazy grid over every authorized row; do not truncate a month or request thumbnails for off-screen items. Limit concurrent month requests to three and thumbnail requests to six. Day groups use each item's local capture date and the device locale's date formatting.

## One continuous list

All months are one scrolling list, so finding an old photo is one drag, not one month at a time. The bucket list already has a count for every month; no server change is needed.

`PhotosTimelineLayout` says where each month lies: a month is a month heading and `ceil(count / columns)` rows, loaded or not, because its days follow each other in the same rows. Heights change only when a body holds another number of photos than the index counted. The list grows both ways from an anchor at the photo the person looks at, so a correction above it does not move the view.

While a refresh reads the index again, the list keeps the month names and counts, with no bodies, so the person keeps their place. Account change, access loss and errors drop those too.

The handle's position maps to a month through the same layout, and its label comes from the bucket key, so a fast drag never names a date that is not there. It shows while the list scrolls and for two seconds after, so that at rest it takes no tap from a tile, and only for a list of more than two screens. It has no semantics node. While it moves, nothing is requested: the list reports no new months in view, and requests not sent yet wait in both loaders, where a tile that leaves the screen drops its own. **Go to month** is the same jump by name, and is the way for a screen reader. It is a button in the host's bar, offered through `PhotosLibraryMonthName` only while there is a list, so Photos and Hub show it without an inactive state. It asks for a year and then a month in two `showStubeChoiceSheet` sheets without a filter. After the jump, focus moves to the month heading with a focus semantics event and no announcement, so the name is read once. The chosen month, or the oldest end after **End**, stays in place while rows change height, until someone scrolls. Page Up, Page Down, Home and End are handled outside the grid's focus scope, so they keep working after a focused tile scrolls away. Pull to refresh works at the newest end of the list. The Library tab goes to the newest photo. The bar names the month of the photos at the top through `PhotosLibraryMonthTitle`.

In Hub, keep bucket items, thumbnail bytes, and decoded images in memory only; do not write them to disk. The Photos app also keeps the months and thumbnails it has shown in the account's session cache, as mobile-apps A31 and `mobile-sync` describe; decoded images stay in memory there too. When the active account changes or access is denied, clear the affected in-memory Library data and rendered images immediately. Ignore late responses and response-body completions after account change, refresh generation change, access loss, bucket eviction, or disposal.

## Selection

A selection holds photos of any months, each bound to the accepted month body it was tapped in. Only a loaded tile can be selected. A removed photo leaves the selection. Access loss, an account change and sign-out end it at once.

A refresh, which every app resume runs, keeps it: the app is resumed after answering a message, and picking photos across months again is the loss this avoids. Each selected photo stays bound to its old body until the month is read again; then it is bound to the new body if that holds the same id and `thumb_v`, and leaves the selection otherwise, as it does when its month is no longer listed. Selected months are read again even when out of view. Add to album is offered only while every selected photo is in an accepted body, and the album picker closes when a refresh starts, so nothing is sent from an old body. A month that cannot be read keeps its photos selected and says why next to Add to album, with Retry. A retryable failure of the bucket list shows its state as usual, and the selection returns with the list. The limit is 500, what one request to add photos to an album takes. A month heading's **Select** only starts selection mode, and no heading offers it while the mode is on; it selects no month as a whole.

## Previous and Next across months

The still viewer's Previous, Next and swipe follow the list's order into the neighboring month, as `photos-library-still-navigation` specifies. The shown month and the one being read join the kept months, so memory stays bounded by the same window. Back returns to the tile of the photo shown, in whichever month.

## Navigation and layout

Use the shared `StubeScaffold` and `StubeMediaGrid`. Library is the default destination, Albums is adjacent, and the trailing Account avatar opens the existing account-selection surface and has the accessible name Account. The Library has no search, backup, selection, viewer, upload, or other inactive affordance. A separate later task may reuse the still-preview flow only after mobile-apps 38.1 ships.

At 390dp width, use three square columns with 20dp content insets and 4dp gutters. At 320dp width, use two square columns. Month headings may compact for short available height. There are no day headings: the first tile of each day carries a date chip, and a day heading for screen readers lies over its top corner. Navigation controls stay reachable, and the last visible tile row remains above the app navigation bar and system insets. Use generated tokens for all presentation values; do not alter brand assets or the wording/gate in mobile-apps 38.1.

## State and problem handling

- A successful empty bucket list shows the empty Library state, as do months that were all read and hold nothing. One empty month among others keeps its heading.
- A month that cannot be read says why in its place. A retryable one offers Retry there, disabled until `Retry-After` has passed; no month is read before then.
- A disabled Photos module follows the existing `404 urn:stube:problem:not-found` contract and shows a disabled state.
- `403 urn:stube:problem:forbidden` on the bucket list or bucket contents clears this active session's Library and shows a denied state. A thumbnail `403 urn:stube:problem:forbidden` or `404 urn:stube:problem:not-found` removes only that asset and its rendered bytes. Neither path retries an authorization failure or missing asset.
- `404 urn:stube:problem:derivative-unavailable` keeps the authorized asset with a retryable thumbnail state; it never falls back to a preview or original.
- `503 urn:stube:problem:photos:library-too-large` shows a distinct limit state and is not treated as an empty library or generic transient error. `429 urn:stube:problem:rate-limited`, `503 urn:stube:problem:unavailable`, and transient transport failures show the retry state for the failed request. Respect `Retry-After` when supplied.
- A rate-limited thumbnail is the exception. The limit covers the whole app, not one photo, so the thumbnail loader holds every request until the latest `Retry-After`, then reloads what is still on screen. It offers retry only when a photo was refused five times in a row, or when `Retry-After` is missing or longer than a minute. A request that was not sent yet is dropped when its tile leaves the screen, so a fast scroll spends the limit on the photos the person stops at.
- `401 urn:stube:problem:unauthenticated` clears only the active session's in-memory Library and shows the existing reauthentication state. The Library does not call sign-out, revoke credentials, or change another account. Active-account replacement and access loss also clear data and prevent stale responses from restoring it.

Errors use the problem `type`, `title`, and `detail`; no error path infers access from a status alone. RFC 9457 remains the problem format. The screen requests no device photo permission. In Hub it remains online-only; the Photos app shows its saved copy when the server can't be reached.

## Portability and rollback

There is no new data owned by this change and nothing new exported. The Photos app's saved copy (mobile-apps A31) is a cache of server data: signing out deletes it with the account's session cache, and a version without it ignores the files until then. Rolling back removes the Library screen and its client facade; the existing Photos API and stored user data remain unchanged.
