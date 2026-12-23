# Spec Delta: photos-online-library

## Purpose

Defines the narrow, online-only Library surface in the native Photos app using the active account session and existing Photos timeline APIs.

## ADDED Requirements

### Requirement: Library uses the active account's existing timeline API

The Photos app SHALL provide an online-only Library using the current signed-in account's active `AccountSession`. It SHALL read the existing timeline bucket list and bucket contents and request visible thumbnails through that account-bound SDK path.

#### Scenario: Load the active account's library

- **WHEN** a signed-in person opens Library
- **THEN** the app requests the existing timeline bucket list and visible bucket contents through the active account session and requests visible `thumb` renditions with each asset's current `thumb_v`

### Requirement: Library reflects server library grants

Library SHALL display assets authorized by the Photos server's library grant, whether or not they belong to an album. It SHALL NOT include assets visible only through album membership, access the device photo library, or request device photo permission. In Hub, Library SHALL NOT persist timeline bodies or thumbnails. The Photos app MAY keep months and thumbnails it has shown, only as `mobile-sync` "Saved items are shown offline" describes.

#### Scenario: Include visible assets outside albums

- **WHEN** an asset is visible to the active principal through its source file's library grant but belongs to no album
- **THEN** the asset appears in the Library according to its timeline bucket

#### Scenario: Album-only access is not library access

- **WHEN** an asset is visible to the active principal only through album membership and has no library grant
- **THEN** the asset does not appear in Library and the app makes no thumbnail request for it

#### Scenario: Guest or link session opens Library

- **WHEN** the current app session is a guest or share-link session rather than a signed-in account session
- **THEN** the app makes no Library bucket or thumbnail request and shows no retained account data

#### Scenario: Library in Hub makes no durable local copy

- **WHEN** the person scrolls Library in Hub, leaves the screen, or closes the app
- **THEN** the app writes no bucket body, thumbnail, validator, or decoded image to durable storage

### Requirement: Library navigation has no inactive actions

The Photos app SHALL make Library the default `StubeScaffold` destination, place the existing Albums destination beside it, and show a trailing Account avatar with an accessible name that opens the existing account-selection surface. The Library SHALL NOT display controls for capabilities that are not active in this surface.

#### Scenario: Open Photos to Library

- **WHEN** the Photos app opens with an active account
- **THEN** Library is selected by default, Albums is adjacent in navigation, and the trailing avatar is announced as Account and opens the existing account-selection surface when activated

#### Scenario: No inactive Library affordances

- **WHEN** the person views Library
- **THEN** no inactive search, backup, selection, upload, or viewer action is displayed or exposed to assistive technology

### Requirement: Library loads months and days in a bounded chronological grid

The Library SHALL order months newest first and load older months as the person scrolls. It SHALL group visible assets by localized day headings and order items by the existing timeline order. It SHALL retain at most three complete month bodies: the active month and its nearest older and newer neighbors. It SHALL use a lazy shared media grid or additive variant and SHALL NOT truncate a month.

#### Scenario: Browse newest then older months

- **WHEN** the person opens Library and scrolls toward older content
- **THEN** the newest month is shown first, older months load in chronological order as needed, no more than three bucket-content requests and six visible-thumbnail requests are in flight, and no more than three complete month bodies are retained

#### Scenario: Return to a newer month

- **WHEN** the person pulls at least 60 px down past the top of an older month, or activates **Newer** there
- **THEN** the next newer month opens at its end, so scrolling up continues in reverse order; a pending or failed step to an older month is dropped, and the newest month offers no **Newer**

#### Scenario: Nudge at the end of a month

- **WHEN** the person drags less than 60 px past either end of a month
- **THEN** the month stays open; a longer pull opens the neighbouring month, one month per drag, and separate drags do not add up

#### Scenario: Month heading out of view

- **WHEN** the open month's heading is scrolled out of view
- **THEN** the bar above the grid shows the month's name until the heading is back

#### Scenario: Another month opens

- **WHEN** a month replaces another one in the Library
- **THEN** a screen reader hears its name once; a refresh of the same month says nothing

#### Scenario: Tap the Library tab while Library is shown

- **WHEN** the person taps the Library tab of the Photos app while Library is shown
- **THEN** the month scrolls to its top; a tap at the top of an older month opens the newest month at its top, except while photos are being selected; neither starts a refresh

#### Scenario: Retain a bounded month window

- **WHEN** the person scrolls to another month
- **THEN** the app retains the active month and at most its nearest older and newer month bodies, evicting farther bodies and their thumbnail and decoded-image bytes while keeping all bucket headings available

#### Scenario: Reach every row in a dense month

- **WHEN** a month has more authorized assets than fit in memory as rendered widgets
- **THEN** the lazy grid makes every authorized row reachable by scrolling without truncation and requests thumbnails only for visible tiles

#### Scenario: Show localized day headings

- **WHEN** a loaded month contains items from multiple local capture dates
- **THEN** the grid groups them under day headings formatted for the device locale, with items retaining the server's timeline order

#### Scenario: 390dp three-column grid

- **WHEN** Library is laid out at 390dp width
- **THEN** it uses three square columns, 20dp side insets, and 4dp gutters

#### Scenario: 320dp compact layout remains reachable

- **WHEN** Library is laid out at 320dp width and short available height
- **THEN** it uses two square columns, compacts the month heading to fit available height, keeps day headings in content flow, leaves navigation reachable, and keeps the final tile row above the navigation bar and system insets

### Requirement: Library reports disabled, denied, empty, loading, and retryable states

The Library SHALL distinguish a disabled Photos module, denied access, an empty library, a library-size limit, bounded loading, and retryable errors. It SHALL use shared state components and RFC 9457 problem details. It SHALL offer retry for retryable failures, not for denied authorization, missing assets, or a library-size limit.

#### Scenario: Photos module is disabled

- **WHEN** the bucket list returns `404 urn:stube:problem:not-found` because Photos is disabled for the household
- **THEN** the Library shows the disabled state and makes no bucket-content or thumbnail request

#### Scenario: Library access is denied

- **WHEN** a bucket-list or bucket-contents request returns `403 urn:stube:problem:forbidden`
- **THEN** the Library clears all visible items and thumbnails, displays the denied problem, and offers no retry that would repeat the forbidden request

#### Scenario: One thumbnail is denied

- **WHEN** a thumbnail request returns `403 urn:stube:problem:forbidden` for one asset
- **THEN** the app removes that asset and its thumbnail from the visible Library and ignores late completions for that asset

#### Scenario: Library is empty

- **WHEN** the bucket list succeeds with no months, or a month contains no visible items
- **THEN** the Library shows its empty state without offering an inactive backup or import action

#### Scenario: Retry a transient failure

- **WHEN** a bucket request returns `429 urn:stube:problem:rate-limited`, a bucket or thumbnail request returns `503 urn:stube:problem:unavailable`, or either fails with a transient transport error
- **THEN** the Library shows a retry action, respects `Retry-After` when supplied, and retries only the failed request without duplicating already visible items

#### Scenario: Rate-limited thumbnails reload themselves

- **WHEN** a thumbnail request returns `429 urn:stube:problem:rate-limited` with a `Retry-After` of one minute or less
- **THEN** the tile keeps its placeholder, the Library sends no thumbnail request until the latest `Retry-After` has passed, and it then requests the thumbnails still on screen without the person doing anything
- **AND** a thumbnail refused five times in a row, or refused without `Retry-After` or with a longer one, offers retry instead

#### Scenario: Scrolled-past thumbnails are not requested

- **WHEN** a tile leaves the screen before its thumbnail request was sent, including while requests wait for `Retry-After`
- **THEN** the Library drops that request and asks again only if the tile returns to the screen

#### Scenario: Thumbnail derivative is unavailable

- **WHEN** a thumbnail request returns `404 urn:stube:problem:derivative-unavailable`
- **THEN** the authorized tile remains and offers retry without requesting the preview or original rendition

#### Scenario: Thumbnail asset is no longer visible

- **WHEN** a thumbnail request returns `404 urn:stube:problem:not-found`
- **THEN** the app removes only that asset from its month presentation and evicts its thumbnail bytes and decoded image without retrying it

#### Scenario: Library exceeds the configured size limit

- **WHEN** the bucket list returns `503 urn:stube:problem:photos:library-too-large`
- **THEN** the app shows a distinct library-size limit state, not the empty or generic retry state

#### Scenario: A transient server error can be retried

- **WHEN** a bucket request returns `429 urn:stube:problem:rate-limited`, or a bucket or thumbnail request returns `503 urn:stube:problem:unavailable`
- **THEN** the app shows retry for the failed request and respects `Retry-After` when supplied

### Requirement: Library revalidates online with session generations

The app SHALL revalidate unconditionally when Library is opened, returns to foreground, is returned to by navigation, or is explicitly pull-refreshed. Each refresh SHALL be bound to the active session and a new refresh generation. Responses SHALL be ignored unless both still match.

#### Scenario: Revalidate on foreground, return, and explicit refresh

- **WHEN** Library opens, the app resumes in the foreground, navigation returns to Library, or the person pulls to refresh in the newest month or in a month that does not scroll
- **THEN** the app requests a fresh bucket index and the visible months through the active account session

#### Scenario: Pull at the top of an older month

- **WHEN** the person pulls down at the top of an older month that scrolls
- **THEN** the next newer month opens and no refresh starts

#### Scenario: A late response belongs to an older refresh

- **WHEN** a later refresh starts before an earlier bucket or thumbnail response completes
- **THEN** the app ignores the earlier response unless both its session identity and refresh generation still match the active request

### Requirement: Refresh replaces complete bucket bodies

A successful `200` SHALL replace the full bucket index or month body, including smaller and empty bodies. The app SHALL remove vanished buckets and assets and evict their thumbnail bytes and decoded-image entries.

#### Scenario: A fresh month body is smaller or empty

- **WHEN** a visible month revalidation returns `200` with fewer items or no items
- **THEN** the app replaces the old body with exactly the new items and evicts thumbnails and decoded images for removed assets

#### Scenario: A fresh bucket index removes months

- **WHEN** a refreshed bucket index returns `200` without a previously listed month or returns an empty list
- **THEN** the app replaces the bucket index and removes all absent month bodies and their thumbnail and decoded-image bytes

### Requirement: Account and access loss clear Library data

The Library SHALL clear prior account data as soon as the active account changes or access is lost. It SHALL ignore late request and response-body completions belonging to an earlier account, generation, revoked access, or disposed screen. It SHALL NOT render, cache, or announce stale content or errors.

#### Scenario: Account changes during bucket loading

- **WHEN** the active `AccountSession` changes while bucket contents or thumbnails are loading
- **THEN** the app immediately clears the previous account's items, thumbnails, and pending loading state, and ignores every late response from that session

#### Scenario: Access is withdrawn while Library is open

- **WHEN** a bucket-list or bucket-contents request returns `403 urn:stube:problem:forbidden` after the person's library access is withdrawn
- **THEN** the app clears the affected items and thumbnails and ignores later completions for the withdrawn content

#### Scenario: The active session expires

- **WHEN** a Library request returns `401 urn:stube:problem:unauthenticated`
- **THEN** the app clears only the active session's in-memory Library, shows the existing reauthentication state, and ignores its late responses without signing out, revoking credentials, or changing another account

#### Scenario: A response body completes after account change

- **WHEN** an old account's thumbnail response body completes after account replacement or screen disposal
- **THEN** its bytes are discarded without rendering, caching, or a screen-reader announcement
