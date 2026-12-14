# Design

## Scope and dependencies

The Library is a native Photos app surface backed by the existing Photos API. It does not add a server route, MCP tool or resource, database schema, migration, CloudEvent, SDK authorization rule, or durable client store. Every request goes through the generated `stube_api` client and the current account-bound `AccountSession`; the Photos server remains authoritative for visibility and authorization.

The screen reads:

- `GET /api/photos/v1/timeline/buckets` for visible months and counts.
- `GET /api/photos/v1/timeline/buckets/{key}` for the selected month's visible items.
- `GET /api/photos/v1/assets/{id}/thumbnail/thumb?v={thumb_v}` for an authenticated thumbnail.

The matching MCP timeline operations remain unchanged. No second client-side authorization interpretation is introduced. Timeline items follow the Photos timeline's library grant: an asset appears when the active principal has `library` access through the source file, whether or not the asset belongs to an album. Album-only access does not add an asset to this Library.

## Loading and session lifecycle

Load the bucket list newest month first. Fetch contents only for the visible month range and adjacent months needed for scrolling, with no more than three bucket-content requests in flight. Request thumbnails only for visible tiles, keep no more than six thumbnail requests in flight, and use the current `thumb_v`. Day groups use each item's local capture date and the device locale's date formatting.

Keep bucket items, thumbnail bytes, and decoded images in memory only. Do not write validators, response bodies, thumbnails, or timeline state to disk. When the active account or its access changes, clear the visible Library data, pending cursor/request state, and rendered images immediately. Bind each response to the session identity and request generation that started it; ignore late responses after account change, access loss, or disposal.

## Navigation and layout

Use the shared `StubeScaffold` and `StubeMediaGrid`. Library is the default destination, Albums is adjacent, and the trailing Account avatar opens the existing account-selection surface and has the accessible name Account. The Library has no search, backup, selection, viewer, upload, or other inactive affordance. A separate later task may reuse the still-preview flow only after mobile-apps 38.1 ships.

At 390dp width, use three square columns with 20dp content insets and 4dp gutters. At 320dp width, use two square columns. Month headings may compact for short available height; day headings remain in normal content flow. Navigation controls stay reachable, and the last visible tile row remains above the app navigation bar and system insets. Use generated tokens for all presentation values; do not alter brand assets or the wording/gate in mobile-apps 38.1.

## State and problem handling

- A successful empty bucket list or empty month shows the empty Library state.
- A disabled Photos module follows the existing `404 urn:stube:problem:not-found` contract and shows a disabled state.
- `403 urn:stube:problem:forbidden` on the bucket list or bucket contents clears all Library data and shows a denied state. A thumbnail denial removes only that asset and ignores its late completions. Neither path retries an authorization failure.
- Retryable RFC 9457 problems and transient transport failures show the existing problem state and retry the failed bucket or thumbnail. Respect `Retry-After` when supplied.
- `404 urn:stube:problem:derivative-unavailable` leaves the authorized tile in place with a retryable missing-thumbnail state; it never falls back to a preview or original.
- `401 urn:stube:problem:unauthenticated`, active-account replacement, and access loss clear prior account data and prevent stale responses from restoring it.

Errors use the problem `type`, `title`, and `detail`; no error path infers access from a status alone. RFC 9457 remains the problem format. The existing screen remains online-only and requests no device photo permission.

## Portability and rollback

There is no new data owned by this change and nothing new written to disk or exported. Rolling back removes the Library screen and its client facade; the existing Photos API and stored user data remain unchanged.
