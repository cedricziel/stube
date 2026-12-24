# Proposal

## Why

The shipped Photos app has an owner album list and contents surface. The broader timeline, offline, search, viewer, and backup work has separate requirements and gates in mobile-apps, including group 19. This proposal adds a separately gated, authenticated online Library surface using the existing timeline bucket and thumbnail APIs, while leaving those requirements and gates intact.

## What Changes

- Add a Photos Library experience in the mobile app using only the signed-in account's active session and the existing timeline bucket-list and bucket-contents APIs plus authenticated thumbnails.
- Make Library the `StubeScaffold` default destination, place Albums beside it, and expose an accessible Account avatar at the trailing edge. Do not show inactive controls or affordances.
- Define chronological month loading, localized day headings, bounded whole-month and request retention, foreground/return/manual revalidation, responsive grid acceptance, typed error handling, and immediate clearing of account data and ignoring of stale responses.
- Show all months as one list with a drag handle and **Go to month**, so a person with years of photos reaches an old month directly (design, One continuous list).
- Keep server data and thumbnails transient: no durable cache, device photo permission, backup flow, or local-library reads are added.
- Record implementation tasks as unchecked, independently gated work, including a small stack API/auth foundation, visible Library delivery, later reuse of the still preview only after mobile-apps 38.1 ships, and documentation with synthetic captures.
- Preserve existing mobile-apps group 19, offline/search/viewer/backup requirements, branding and typography, and the text and gate of task 38.1 without edits.

## Capabilities

### New Capabilities

- `photos-online-library`: Authenticated, online-only Photos Library browsing and its responsive presentation in the Flutter app.

### Modified Capabilities

- None. This change adds a separate Library surface and does not revise the existing timeline, backup, search, viewer, albums, or brand requirements.

## Impact

- Owner: the Photos app client surface only; this is not a Photos server-module feature or a core addition.
- Affected area: `clients/apps/photos` and its use of the existing account-bound `stube_core` session and generated Photos API client.
- REST: no endpoint is added or changed. The surface reads `GET /api/photos/v1/timeline/buckets`, `GET /api/photos/v1/timeline/buckets/{key}`, and `GET /api/photos/v1/assets/{id}/thumbnail/thumb?v={thumb_v}`.
- MCP: no tool or resource is added or changed.
- Data/schema: no database tables, migrations, CloudEvents, or durable client data are introduced.
- Standards: RFC 9457 problem details remain the error contract. No additional standard is needed for an online-only native browsing surface; localized headings use the app's existing localization facilities.
- Non-goals: changes to group 19 or 38.1; offline timeline persistence; search; full viewer, sharing, edits, backup, device-library permissions, external compatibility adapters, or any dormant/inactive controls.
