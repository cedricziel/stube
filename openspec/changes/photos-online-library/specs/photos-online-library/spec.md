# Spec Delta: photos-online-library

## Purpose

Defines the narrow, online-only Library surface in the native Photos app using the active account session and existing Photos timeline APIs.

## ADDED Requirements

### Requirement: Library uses the active account's existing timeline API

The Photos app SHALL provide an online-only Library using the current signed-in account's active `AccountSession`. It SHALL read the existing timeline bucket list and bucket contents and request visible thumbnails through that account-bound SDK path.

#### Scenario: Load the active account's library

- **WHEN** a signed-in person opens Library
- **THEN** the app requests the existing timeline bucket list and visible bucket contents through the active account session and requests visible `thumb` renditions with each asset's current `thumb_v`

### Requirement: Library reflects server library grants without durable caching

Library SHALL display assets authorized by the Photos server's library grant, whether or not they belong to an album. It SHALL NOT include assets visible only through album membership, access the device photo library, request device photo permission, or persist timeline bodies or thumbnails to durable storage.

#### Scenario: Include visible assets outside albums

- **WHEN** an asset is visible to the active principal through its source file's library grant but belongs to no album
- **THEN** the asset appears in the Library according to its timeline bucket

#### Scenario: Album-only access is not library access

- **WHEN** an asset is visible to the active principal only through album membership and has no library grant
- **THEN** the asset does not appear in Library and the app makes no thumbnail request for it

#### Scenario: Guest or link session opens Library

- **WHEN** the current app session is a guest or share-link session rather than a signed-in account session
- **THEN** the app makes no Library bucket or thumbnail request and shows no retained account data

#### Scenario: Library makes no durable local copy

- **WHEN** the person scrolls Library, leaves the screen, or closes the app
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

The Library SHALL order months newest first and load older months as the person scrolls. It SHALL group visible assets by localized day headings within each month, order items by the existing timeline order, and allow no more than three bucket-content requests and six thumbnail requests in flight. It SHALL use the shared media grid or an additive variant of it rather than a screen-specific duplicate.

#### Scenario: Browse newest then older months

- **WHEN** the person opens Library and scrolls toward older content
- **THEN** the newest month is shown first, older months load in chronological order as needed, no more than three bucket-content requests are in flight, and no more than six visible-thumbnail requests are in flight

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

The Library SHALL distinguish a disabled Photos module, denied access, an empty library, bounded loading, and retryable errors. It SHALL use the shared state components and RFC 9457 problem details. It SHALL offer retry for retryable failures, not for denied authorization.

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

- **WHEN** a bucket or thumbnail request returns `429 urn:stube:problem:rate-limited` or `503 urn:stube:problem:unavailable`, or fails with a transient transport error
- **THEN** the Library shows a retry action, respects `Retry-After` when supplied, and retries only the failed request without duplicating already visible items

#### Scenario: Thumbnail derivative is unavailable

- **WHEN** a thumbnail request returns `404 urn:stube:problem:derivative-unavailable`
- **THEN** the authorized tile remains and offers retry without requesting the preview or original rendition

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
- **THEN** the app clears prior account items and thumbnails, shows the signed-out state, and ignores late responses from the expired session

#### Scenario: A response body completes after account change

- **WHEN** an old account's thumbnail response body completes after account replacement or screen disposal
- **THEN** its bytes are discarded without rendering, caching, or a screen-reader announcement
