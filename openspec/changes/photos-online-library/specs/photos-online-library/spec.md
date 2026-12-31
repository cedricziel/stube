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

### Requirement: Library shows one continuous chronological list

The Library SHALL show every month in one list, newest first, each with its month heading and its photos in the existing timeline order, the days of a month following each other in the same rows. It SHALL NOT make the person switch months. It SHALL use a lazy shared media grid or additive variant and SHALL NOT truncate a month.

#### Scenario: Scroll from one month into the next

- **WHEN** the person scrolls past the last photo of a month
- **THEN** the next older month follows in the same list, and scrolling back up returns through the same photos, with no button and no pull between months

#### Scenario: A month that is not loaded yet

- **WHEN** a part of a month that has no loaded body comes into view
- **THEN** the list shows its heading and empty tiles sized from the bucket's count, and loads its body with at most three bucket-content requests in flight

#### Scenario: A loaded month keeps the person's place

- **WHEN** a body arrives, is refreshed, or changes height for any month, including one above the view
- **THEN** the photo at the top of the view stays where it is

#### Scenario: Photos per row keeps the person's place

- **WHEN** the person changes Photos per row or the window is resized
- **THEN** the photo at the top of the view stays at the top

#### Scenario: Month heading out of view

- **WHEN** the month heading of the photos at the top is scrolled out of view
- **THEN** the bar above the grid shows that month's name until a heading takes its place

#### Scenario: Tap the Library tab while Library is shown

- **WHEN** the person taps the Library tab of the Photos app while Library is shown, and no photos are being selected
- **THEN** the list goes to the newest photo without starting a refresh

### Requirement: Library finds a month quickly

The Library SHALL offer a handle at the edge of the list that can be dragged to any month, shown while a list of more than two screens scrolls and shortly after, and a **Go to month** choice that reaches the same months without dragging. Both SHALL take month names and order from the bucket list, never from loaded photos.

#### Scenario: Drag the handle

- **WHEN** the person drags the handle
- **THEN** a label beside it names the month and year under it, taken from the bucket list, and the list follows with headings and tiles

#### Scenario: Nothing is requested while the handle moves

- **WHEN** the handle is moving
- **THEN** no bucket body and no thumbnail is requested until it rests for 200 ms or is released, and then only for what is in view and the month on each side

#### Scenario: Go to month

- **WHEN** the person opens **Go to month**, chooses a year and then a month that has photos
- **THEN** the list shows that month from its first photo, focus moves to its heading and a screen reader hears its name once

#### Scenario: Keyboard

- **WHEN** the list has keyboard focus
- **THEN** Page Up and Page Down move by one view, Home goes to the newest photo and End to the oldest, and **Go to month** is reachable without a pointer

### Requirement: Library selects photos across months

The Library SHALL let the person select loaded photos of any months in the list, up to the 500 one request to add photos to an album takes, and SHALL bind each selected photo to the accepted month body it was selected from.

#### Scenario: Select from two months

- **WHEN** the person is selecting and taps a photo of another month than the one they started in
- **THEN** it is selected too, the count in the live region includes it, and Add to album names both

#### Scenario: One photo too many

- **WHEN** 500 photos are selected and the person taps another
- **THEN** it is not selected, the screen says in words that 500 is the most, and a screen reader hears that once for each such tap

#### Scenario: A selected photo goes away

- **WHEN** a selected photo is removed or denied
- **THEN** it leaves the selection and the others stay
- **WHEN** access is lost, the account changes or the person signs out
- **THEN** the selection ends at once

#### Scenario: Refresh while selecting

- **WHEN** the Library is refreshed, as it is when the app returns to the foreground, while photos are selected
- **THEN** selection mode stays on, an open album picker closes, and Add to album waits until every selected month was read again
- **WHEN** those months were read
- **THEN** a selected photo still in its month with the same id and thumbnail version stays selected, one that is gone or whose month is gone leaves the selection and the count says so, and photos new to a month change nothing

#### Scenario: A selected month cannot be read

- **WHEN** a month with selected photos cannot be read again
- **THEN** its photos stay selected, Add to album is not offered, and the reason is shown next to it with Retry, which sends nothing before `Retry-After` has passed

### Requirement: Library keeps a bounded amount in memory

The Library SHALL keep the bucket list, the month bodies in view with the nearest month on each side and those with a selected or open photo, tiles only for what is in or near view, and thumbnail bytes for at most 600 tiles, dropping the least recently shown first. Decoded images SHALL stay within the platform image cache's limit.

#### Scenario: Scroll through years

- **WHEN** the person scrolls or jumps across many months
- **THEN** bodies of months that are no longer in view or next to it, and hold no selected or open photo, are dropped with their pending requests and thumbnails, while every month keeps its place in the list

#### Scenario: Reach every row in a dense month

- **WHEN** a month has more authorized assets than fit in memory as rendered widgets
- **THEN** the lazy grid makes every authorized row reachable by scrolling without truncation and requests thumbnails only for visible tiles

#### Scenario: Offline, a month that was not saved

- **WHEN** the server cannot be reached and a month in view has no saved copy
- **THEN** the list keeps that month's place and says its photos need the server, and saved months show as usual

#### Scenario: Date the first photo of each day

- **WHEN** a loaded month contains items from multiple local capture dates
- **THEN** the first tile of each day carries a short date chip at its top left, formatted for the device locale, with its year where that is older than the year of the newest month, with no day heading between the days and items retaining the server's timeline order
- **AND** while that tile is selected, the check mark takes the chip's place

#### Scenario: A screen reader moves by day

- **WHEN** a screen reader reads a loaded month or moves by headings
- **THEN** each day has one heading with its full local date, read before the first photo of that day, and the chip is not read as well

#### Scenario: 390dp three-column grid

- **WHEN** Library is laid out at 390dp width
- **THEN** it uses three square columns, 20dp side insets, and 4dp gutters

#### Scenario: 320dp compact layout remains reachable

- **WHEN** Library is laid out at 320dp width and short available height
- **THEN** it uses two square columns, compacts the month heading to fit available height, keeps each date chip inside its tile, leaves navigation reachable, and keeps the final tile row above the navigation bar and system insets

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

- **WHEN** the bucket list succeeds with no months, or every listed month is read and contains no items
- **THEN** the Library shows its empty state without offering an inactive backup or import action

#### Scenario: One month is empty

- **WHEN** a month contains no items and another month does, or is not read yet
- **THEN** the empty month keeps its heading with a count of no items and the list shows the other months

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

- **WHEN** Library opens, the app resumes in the foreground, navigation returns to Library, or the person pulls to refresh at the newest end of the list
- **THEN** the app requests a fresh bucket index and the months in view through the active account session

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
