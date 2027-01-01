# Spec Delta: photos-library-still-navigation

## Purpose

Defines an online, memory-only still viewer opened from the Library still preview: adjacent navigation across the Library, 2x preview zoom and a stable return position. It builds on photos-online-library task 3.1, fails closed like it, and leaves the full viewer to mobile-apps task 20.1. A valid Library is one that is mounted, not disposed, and in the current session, including its reset and reauthentication states. Each rule is stated once here; design.md holds the Back target table and tasks.md names the tests.

## ADDED Requirements

### Requirement: Library still viewer uses only the authenticated preview rendition

The Photos app SHALL open a still viewer from the Library still preview. It SHALL fetch only the existing `preview` rendition (`PhotosApi.getAssetThumbnail`, variant `preview`, the asset's current `thumb_v`) through the active account-bound `AccountSession`. It SHALL NOT fetch the original, play video or motion, show Live Photo, offer an info sheet, a Files link, sharing, selection or edits, store anything offline, or rely on any new server route, MCP tool or authorization rule.

#### Scenario: Open a still from the Library

- **WHEN** a signed-in person activates a still photo in the Library
- **THEN** the viewer requests only that asset's `preview` rendition with its current `thumb_v` through the active account session, and makes no original, thumbnail, motion or other request

#### Scenario: Viewer offers no out-of-scope action

- **WHEN** the viewer is open on a still
- **THEN** it shows no info, Files link, share, select, edit, video or download control, and exposes none to assistive technology

### Requirement: A result applies only to the request that owns the current asset and route

Before any Previous or Next is exposed, the viewer SHALL bind its ownership guard, denial, 401 and retry callbacks, late-result discard, eviction on a move and the cross-asset 429 hold to the current asset. A result, success or error, SHALL apply only if its request still owns the current asset and its own route. A late result for an earlier asset SHALL be inert.

#### Scenario: A to B denial quarantines only B

- **WHEN** the person moves from asset A to asset B and B's preview answers typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** only B is quarantined, A is untouched, and the viewer closes as in 3.1

#### Scenario: Unrelated denial keeps the preview

- **WHEN** a sibling's grid thumbnail request or an unrelated month is denied without a refresh or body replacement, with or without an earlier move from A to B
- **THEN** the current preview stays with its bytes, decoded entry, paint and semantics, and a later quarantine of the current asset hides it on the first frame

#### Scenario: The grid quarantines the previous asset

- **WHEN** the person moved from A to B and the grid's own thumbnail request for A then answers typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** B stays open and unchanged, and A has no tile

#### Scenario: A covered viewer's own typed denial

- **WHEN** another route covers the viewer, with or without an earlier move from A to B, and the current asset's own held response answers typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** only that asset is quarantined, from the first frame after retirement it has no bytes, decoded entry or image, only the viewer's own route is removed and it is unmounted, and the covering route keeps focus

#### Scenario: A covered viewer's own 401

- **WHEN** another route covers the viewer, with or without an earlier move from A to B, and the current asset's own held response answers 401
- **THEN** nothing is quarantined and nobody is signed out, the Library shows its reauthentication status, from the first frame after retirement the viewer has no bytes, decoded entry or image, only its own route is removed and it is unmounted, and the covering route keeps focus

#### Scenario: The grid quarantines the current asset while covered

- **WHEN** another route covers the viewer, with or without an earlier move from A to B, and the grid's own thumbnail request for the current asset answers typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the current asset is quarantined, from the first frame after retirement it has no bytes, decoded entry or image, only the viewer's own route is removed and it is unmounted, and the covering route keeps focus

#### Scenario: Late errors after navigation are inert

- **WHEN** a late typed 403 `urn:stube:problem:forbidden`, a typed 404 `urn:stube:problem:not-found` or a body for A completes after the person moved from A to B
- **THEN** it cannot quarantine B, change what is displayed, or be announced, and, as in 3.1, a superseded request's late result is discarded, so it does not quarantine A either

### Requirement: A denied current asset is quarantined and closes the viewer

A typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` on the current asset, from its own preview request or from the grid, SHALL clear its bytes, decoded entry, paint and semantics on that frame, quarantine only that asset, invalidate pending callbacks, and close the viewer as 3.1 does. A 404 `urn:stube:problem:derivative-unavailable` SHALL keep the asset and offer Retry with no fallback rendition.

#### Scenario: The current asset is denied

- **WHEN** the current preview answers a typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** its bytes and decoded entry are cleared, the asset has no tile, semantics, thumbnail request or reopen action, and the viewer closes

#### Scenario: A neighbor loses access before it opens

- **WHEN** the person activates Next and the sibling's preview answers a typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** that sibling is quarantined and the viewer closes

#### Scenario: External quarantine of the current item

- **WHEN** a grid thumbnail typed 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` quarantines the current item while the viewer covers the grid, whether or not the person moved
- **THEN** on that frame its bytes, decoded entry, paint and semantics are cleared, pending callbacks are invalidated, and the viewer closes

#### Scenario: Untyped 403 or 404 is retryable

- **WHEN** the current preview answers an untyped 403 or 404
- **THEN** the asset is not quarantined and the existing retry behavior applies

#### Scenario: Preview derivative is not ready

- **WHEN** the current preview answers 404 `urn:stube:problem:derivative-unavailable`
- **THEN** the asset stays in the Library, the viewer shows Retry for the same `preview`, and requests no thumbnail, original or motion rendition

### Requirement: Previous and Next follow the list's order across months

The viewer SHALL move between the available still photos in the order the Library list renders them: the months of the bucket list, newest first, and each month's stills after day grouping. Videos are passed over. Controls and the count SHALL update immediately on every sibling removal.

#### Scenario: Move to the next photo

- **WHEN** the person activates Next on the third of 42 stills in the month
- **THEN** the viewer shows the fourth still in rendered order and requests only that asset's `preview`

#### Scenario: Non-adjacent same-day items follow the rendered grid

- **WHEN** the loader order is a morning photo, an item from another day, then an evening photo of the first day, and the grid renders both photos of the first day together
- **THEN** Next from the morning photo shows the evening photo, and the position follows the rendered order

#### Scenario: One still in the Library

- **WHEN** the Library holds exactly one available still
- **THEN** neither Previous nor Next is shown

#### Scenario: Videos are skipped

- **WHEN** the rendered order contains a video between two stills
- **THEN** Next and Previous pass over the video and the position counts only stills

#### Scenario: A sibling is quarantined elsewhere

- **WHEN** a thumbnail denial removes a sibling while another still is shown
- **THEN** the accepted-month token is unchanged so the viewer stays open, the controls and the count update at once, no control targets the removed sibling, and if the focused Previous or Next vanishes focus moves to the surviving opposite control, else the image region, while the new "Photo N of M" is announced once without revealing the removed item

### Requirement: Previous and Next go on into the neighboring month

Previous, Next and swipe SHALL go on into the neighboring month, reading it when it is not loaded, and pass over a month that holds no still. A control SHALL be absent when the Library has no still in its direction; a month not yet read is assumed to hold one. The month shown stays loaded, and a month left is kept only as the list keeps it.

#### Scenario: Next goes into the older month

- **WHEN** the person activates Next on the last still of a month and an older month exists
- **THEN** the viewer reads that month if it is not loaded, says that it is loading it, and shows its first still; Previous likewise shows the last still of the newer month

#### Scenario: A month without a still is passed over

- **WHEN** the neighboring month reads as empty or holds only videos
- **THEN** the viewer goes on to the month beyond it, and when there is none the control disappears and the viewer says "No more photos"

#### Scenario: A neighboring month cannot be read

- **WHEN** the read fails because the server cannot be reached, asks to wait, or answers not-found for that month
- **THEN** the current photo stays, the viewer says which month it could not load and why, no further read happens until the person activates the control again, none happens while a `Retry-After` wait runs, and a not-found answer does not read the bucket list again

#### Scenario: Access or account is lost while reading

- **WHEN** the read answers that access was lost or sign-in is needed, or the account or refresh generation changes
- **THEN** the viewer closes as for any such change

#### Scenario: A late month changes nothing

- **WHEN** the person moves to another photo or closes the viewer before the read answers
- **THEN** the late answer does not change the photo shown, the controls or any message

### Requirement: Navigation is announced and never depends on a gesture

Previous and Next SHALL be buttons with accessible names. The viewer SHALL announce its position, such as "Photo 3 of 42", counting the available stills of the shown month with that month's heading after a move into it, and each end of a month it reaches. Horizontal swipe SHALL navigate only at 1x zoom. A vanishing focused control hands on focus as below, and a swipe moves focus no other way.

#### Scenario: A focused control vanishes

- **WHEN** a control that had focus disappears
- **THEN** focus moves to the surviving opposite control, and when none survives to the image region, never the position label

#### Scenario: Announce the position

- **WHEN** the viewer shows the fourth of 42 stills
- **THEN** it announces "Photo 4 of 42" and exposes the position to assistive technology with the month heading

#### Scenario: Reach an end of the month

- **WHEN** the person moves to the last or first available still of the shown month
- **THEN** the viewer announces "Last photo in this month" or "First photo in this month", the matching Next or Previous is absent only when the Library has no still beyond, and focus then moves to the opposite control if present, otherwise to the image region, only if the vanishing control had focus

#### Scenario: Keyboard operation

- **WHEN** the person uses Tab, Shift+Tab, Enter and Space
- **THEN** focus order is Back, Add to album and any copy or save actions when available, the image, Previous, Next, Reset when shown, Enter or Space on a focused control activates it, and the position label, programmatically focusable, is not a tab stop

#### Scenario: A swipe leaves focus where it is

- **WHEN** a swipe moves the viewer, and then a swipe reaches an end so that a focused Next or Previous vanishes
- **THEN** focus stays where it was, except that the vanishing focused control hands focus to the surviving opposite control or, when none survives, the image region

#### Scenario: Swipe only at 1x

- **WHEN** the person swipes horizontally at 1x zoom
- **THEN** the viewer moves to the adjacent still, and while zoomed the same drag pans the image and does not navigate

### Requirement: Inspect a focused photo with arrow keys

While a loaded photo has keyboard focus, the shared viewer SHALL use plain Left and Right at 1x to move once per press as Previous and Next do, into the neighboring month too. Home and End SHALL jump to the first or last still of the shown month. Above 1x the four arrow keys SHALL pan toward the indicated edge within the same bounds as a drag. Neither action may operate on a retired photo or interrupt a copy.

#### Scenario: Browse with the keys

- **WHEN** a person presses Right at 1x on the penultimate still of a month, holds the key and then presses Right again
- **THEN** the month's last still is loaded once, the next press shows the older month's first still, and focus stays on the photo

#### Scenario: Reach a corner while zoomed

- **WHEN** a person zooms a photo and presses Right and Down past the edges
- **THEN** the bottom right corner stays in view, with no new request or change of photo

### Requirement: Zoom without a pointer

The shared Library viewer in Hub and Photos SHALL let a person activate a loaded photo with Enter or Space while it has keyboard focus, or with the screen reader tap action. Activation SHALL zoom to 2x around the centre at 1x and reset any zoom to 1x, without fetching another rendition or changing focus. A held key SHALL NOT toggle repeatedly.

#### Scenario: Activate the photo without a pointer

- **WHEN** a person focuses the loaded photo, presses Enter, then presses Space
- **THEN** the preview zooms to 2x and returns to 1x with focus on the same photo and no further request

#### Scenario: Zoom with a screen reader

- **WHEN** a person activates the photo through its accessibility action
- **THEN** the preview zooms and offers reset through the same action, and losing access removes the action with the photo

### Requirement: The preview alone zooms to 2x

The viewer SHALL support pinch and double-tap zoom. Up to 2x it SHALL show the preview rendition only and SHALL NOT fetch the original; a double tap zooms to 2x. Past 2x and up to 5x, mobile-apps "Viewer" governs the original. Double-tap or a labeled Reset control SHALL restore 1x; Reset SHALL appear and be announced only while the scale is above 1x. Navigating SHALL reset zoom.

#### Scenario: Zoom in and reset

- **WHEN** the person zooms to at most 2x, then double-taps or activates Reset
- **THEN** the preview is the only rendition requested, and 1x is restored

#### Scenario: Reset appears only while zoomed

- **WHEN** the viewer is at 1x, then zoomed above 1x, then restored to 1x
- **THEN** Reset is absent and not announced at 1x, present and announced while zoomed, and absent again afterwards with focus following the focus rule above

#### Scenario: A zoomed drag pans

- **WHEN** the viewer is zoomed above 1x and the person drags
- **THEN** the same asset and decoded image stay, the offset changes, the viewer does not navigate, and no new preview request is made

#### Scenario: Pinch past 5x

- **WHEN** the person pinches beyond 5x
- **THEN** the scale stays at 5x

#### Scenario: Navigation resets zoom

- **WHEN** the person is zoomed and moves to another still
- **THEN** the new still is shown at 1x and Reset is absent

#### Scenario: Access is lost while zoomed

- **WHEN** the current preview is zoomed and its asset is quarantined or its session ends
- **THEN** the zoomed image, its decoded entry and its semantics are cleared on that frame

### Requirement: Fetching and memory are bounded

The viewer SHALL keep at most one preview request in flight, cancel or discard the superseded request when it navigates, and SHALL NOT prefetch. While loading, no completed preview buffer and no decoded image-cache entry SHALL be live, only the in-flight body. After a load, at most one buffer and one decoded entry SHALL be live, evicted on navigation, Back, denial, session or account change and disposal. The viewer SHALL write nothing to disk.

#### Scenario: Rapid navigation keeps one request

- **WHEN** the person activates Next several times before the first response arrives
- **THEN** each move cancels or discards the earlier request, at most one request is in flight, and only the last asset's preview is displayed

#### Scenario: No prefetch

- **WHEN** a still is displayed
- **THEN** the viewer makes no request for its neighbors until the person moves to them

#### Scenario: Zero completed entries while loading

- **WHEN** the person moves to another still and its request is in flight
- **THEN** the previous buffer and decoded entry are already released, and none is live except the in-flight body

#### Scenario: Denial and disposal drop memory to zero

- **WHEN** the current asset is denied or the viewer is disposed
- **THEN** no preview bytes and no decoded image-cache entry remain live

#### Scenario: Memory only

- **WHEN** the person views, navigates, zooms or leaves the viewer
- **THEN** no preview bytes or decoded image are written to durable storage

### Requirement: A rate limit holds viewer preview requests

A `429 urn:stube:problem:rate-limited` with a `Retry-After` on the request that owns the current asset SHALL hold all preview requests of that viewer until it expires, including after a move, for one viewer lifetime. A superseded 429 is inert. The per-asset deadline, keyed by account, asset and `thumb_v`, also applies and the stricter wins, so navigating cannot bypass a `Retry-After`.

#### Scenario: Moving does not bypass a rate limit

- **WHEN** a preview for A answers 429 with a `Retry-After` that has not elapsed, the person moves to B, and later the deadline passes and the person retries
- **THEN** no request for B is made before the deadline, the rate-limited state is shown for B, and exactly one request for B is made after it

#### Scenario: A per-asset deadline holds across viewer lifetimes

- **WHEN** a preview for A answers 429 with a `Retry-After` that has not elapsed, the person goes Back, opens B afresh and B is requested, and then moves from B to A before the deadline
- **THEN** no request for A is made before A's deadline, the rate-limited state is shown for A, and exactly one request for A is made after it

#### Scenario: A 429 on the moved-to asset holds it across reopen

- **WHEN** the person moves from A to B, B's own owning request answers 429 with a `Retry-After` that has not elapsed, and the person goes Back and reopens B before the deadline
- **THEN** B shows the rate-limited state, zero requests are made for B before B's deadline, and exactly one is made after it

#### Scenario: A superseded 429 is inert

- **WHEN** the person moves from A to B and a late 429 with a `Retry-After` for A then completes
- **THEN** no hold applies to B, B's request is not delayed, and nothing is displayed or announced for A

#### Scenario: The hold ends with the viewer

- **WHEN** a preview for A answers 429 with a `Retry-After` that has not elapsed, the person goes Back, and then opens B afresh from the grid
- **THEN** B is requested normally, and opening A again before the deadline stays held by the existing per-asset account deadline

### Requirement: The viewer names a photo by when it was taken

The viewer's title SHALL be the date the photo was taken, with the time below it, on the clock where it was taken.

#### Scenario: A photo with a date

- **WHEN** the viewer shows a photo taken on April 5, 2026 at 12:00
- **THEN** its title is that date with the time below it, and screen readers also get the day of the week
- **AND** on a narrow screen the title gets smaller rather than being cut

#### Scenario: A photo without a date

- **WHEN** the photo has no readable date
- **THEN** its title is "Photo"

### Requirement: Viewer chrome keeps Back and handles system Back and Escape

The viewer SHALL keep the leading "Back to Library" control. Previous, Next and Reset SHALL sit inside the safe area, have at least the size `tokens.targetMin` (`StubeDimensions.targetMin`) and the touch area `tokens.touchTarget` (`StubeDimensions.touchTarget`), and not overlap at 390dp or 320dp. System Back and Escape SHALL behave exactly like the Back control.

#### Scenario: Chrome is kept

- **WHEN** the viewer opens
- **THEN** the "Back to Library" control and the date and time the photo was taken are shown

#### Scenario: Controls fit the safe area

- **WHEN** the viewer is laid out at 390dp and at 320dp short height
- **THEN** Previous, Next and Reset are inside the safe area, at the token sizes, and clear of each other

#### Scenario: System Back and Escape equal Back

- **WHEN** the person uses system Back or Escape
- **THEN** the viewer closes through the same path as the Back control and applies the same return case

### Requirement: Refresh, session and access changes close the viewer immediately

A change of the session generation (the active `AccountSession`), the refresh generation, the accepted month token (`PhotosLibraryAcceptedMonth`) or Library access SHALL clear the viewer's bytes, decoded entry, paint and semantics on that frame and close it. The one exception: a read made beside kept photos moves the still to the new token that holds its photo. A session change always clears and resets the Library; a refresh does not. A 401 shows the reauthentication state without signing out.

#### Scenario: Refresh generation changes while viewing

- **WHEN** the refresh generation changes or the accepted month-response token is replaced while the viewer is open, other than by a read beside kept photos, with or without navigation
- **THEN** on that frame the viewer clears and closes, including when B, reached by navigation, was dropped by the refresh

#### Scenario: Back after a moment away

- **WHEN** the Library keeps its photos, and the app returns to the foreground with a viewer open
- **THEN** the viewer stays open while its photo is still there, also when the read is refused, and closes when the photo is gone, access was taken or the sign-in ended

#### Scenario: Session change is distinct from refresh

- **WHEN** the session generation changes while the viewer is open
- **THEN** the viewer clears and closes, the Library clears and resets its state, and every late old-session result is discarded, whereas a refresh keeps the Library's state

#### Scenario: Session expires while viewing

- **WHEN** a viewer request answers 401 `urn:stube:problem:unauthenticated`
- **THEN** the viewer closes, the Library shows its existing reauthentication state, and no account is signed out or changed

#### Scenario: Library access is lost while viewing

- **WHEN** a Library request answers 403 `urn:stube:problem:forbidden` while the viewer is open
- **THEN** the viewer clears and closes on that frame and shows no stale sibling

### Requirement: Back without navigation restores the exact offset and source tile

On Back without navigation, the Library SHALL focus the authorized source tile and keep the exact original offset unless the viewport resized. After a resize it SHALL keep the current offset if the tile is fully visible or reveal the nearest edge otherwise. It SHALL retain month data without requesting buckets or reloading retained thumbnails. The Back target table in design.md decides ties.

#### Scenario: Open, zoom and go Back

- **WHEN** the person opens a still, zooms it, and activates Back without resizing or a successful Previous, Next or swipe move
- **THEN** the Library shows the exact original scroll offset, focus is on the same source tile, and no bucket request or reload of retained thumbnails occurs

#### Scenario: The grid resizes behind the viewer

- **WHEN** a member resizes the window while viewing an authorized still and goes Back without moving to another photo
- **THEN** the Library reveals and focuses that tile in the resized grid without reloading the month or buckets
- **AND** an automatic dismissal still uses the safe target

### Requirement: Back after navigation reveals the last-viewed tile

When the person returns with Back after a successful Previous, Next or swipe move, the currently shown item decides, per the Back target table in design.md. If it is authorized, including while loading, rate-limit held or derivative-unavailable, its tile is the target. Visible means inside the viewport excluding app bars and system insets. The Library SHALL keep the offset if the tile is visible, otherwise scroll to the nearest edge within 1dp, then focus the tile.

#### Scenario: Back to a visible tile

- **WHEN** the person moves to a neighbor whose tile is visible at the original offset and activates Back
- **THEN** the scroll offset is unchanged, focus is on that neighbor's tile, and no bucket request is made

#### Scenario: Back to a tile that scrolled away

- **WHEN** the last-viewed tile is outside the viewport and the person activates Back
- **THEN** the list scrolls the minimum needed to reveal that tile, month data is retained, and focus is on that tile

#### Scenario: Reveal survives later layout, bounded

- **WHEN** rows between the viewport and the tile are not yet built
- **THEN** the reveal re-runs after layout for at most two passes, and when the target or month is invalidated first or the tile is still not visible, focus goes to the safe target below

#### Scenario: A swipe-only move

- **WHEN** the person swipes from A to B and activates Back
- **THEN** this is case 2 and Back targets B's tile

#### Scenario: A sibling is denied after moving

- **WHEN** the person moves from A to B, the grid then quarantines A, and the person activates Back
- **THEN** Back targets B's tile, and A has no tile or announcement

#### Scenario: Revealing tiles requests their thumbnails

- **WHEN** the return makes tiles visible whose thumbnails are uncached and that are eligible (authorized, not quarantined), including row-mates of the target
- **THEN** the existing thumbnail loader receives the normal first demand for every such tile and drains it with at most six in flight, respecting per-asset retry and failure deadlines and the reauthentication state, and no retained month data or cached thumbnail reloads

### Requirement: Automatic dismissal focuses a safe target

The safe target is the retained, authorized month heading in the accepted body, otherwise the Library status or heading region, and for a 401 the reauthentication status. If focus moves after the viewer closes without Back, with or without an earlier move, by a session, account, access, refresh-generation, accepted-token or quarantine change or a 401, it SHALL go to the safe target, never to a tile, by Back's last-viewed rule or by the route's remembered focus, not even for one frame.

#### Scenario: The month heading is the target

- **WHEN** focus moves after an automatic dismissal, with or without an earlier move, and the month heading is retained and authorized
- **THEN** focus goes to the heading

#### Scenario: The status or heading region is the target

- **WHEN** focus moves after an automatic dismissal and the month heading is gone, or the dismissal was a 401
- **THEN** focus goes to the Library status or heading region, which for a 401 is the reauthentication status

#### Scenario: A refresh that retains the tiles

- **WHEN** a refresh-generation change closes the viewer with the source tile retained, or after a move from A to B with A and B both retained, and the remembered focus pointed at that tile
- **THEN** on no frame, from the viewer's own pop through the pop of every route that covered it, is focus on the source, A's or B's tile, and a cover still present keeps its focus

#### Scenario: The safe target is made visible

- **WHEN** focus moves to a safe target that is not visible
- **THEN** the offset is kept if the heading is visible, and otherwise the list scrolls minimally to show it

### Requirement: Automatic dismissal moves focus once, at the eligible moment

The eligible moment is the viewer closing with no route above it, or the pop of the route that covered it. At that moment, and only if the Library is valid and the top route, focus and one neutral announcement SHALL move once, together. While the dismissed viewer is covered the covering route keeps focus, the Library SHALL NOT take it, and nothing is announced. Nothing SHALL re-focus or announce later, whatever happens at the eligible moment.

#### Scenario: An uncovered dismissal

- **WHEN** the viewer closes with no route above it while the Library is valid, with or without an earlier move
- **THEN** focus goes once to the safe target with one neutral announcement ("Preview closed", or for a 401 only the reauthentication live region), made after the viewer's route is removed, and nothing re-focuses or announces later

#### Scenario: A covered dismissal awaits the pop

- **WHEN** the viewer is dismissed while another route covers it
- **THEN** only the viewer's own route is removed, the covering route keeps focus, nothing is announced, and no eligibility is evaluated until that route pops

#### Scenario: The cover pops onto a valid, top Library

- **WHEN** the covering route pops while the Library is valid and the top route, with or without an earlier move
- **THEN** focus goes once to the then-current safe target with one neutral announcement at the pop, and nothing re-focuses or announces later

#### Scenario: An invalid Library at an uncovered dismissal

- **WHEN** the viewer closes with no route above it while the Library is invalid or disposed
- **THEN** no focus moves and nothing is announced, at that moment or later

#### Scenario: Another route is still on top at the pop

- **WHEN** the covering route pops while the Library is invalid or another route is still on top
- **THEN** no focus moves and nothing is announced, at that moment or later

### Requirement: Automatic dismissal makes one neutral announcement

The Library, never the viewer, SHALL make the announcement, after the viewer's route is removed. Except for a 401 it is one explicit announcement of "Preview closed", naming no asset. After a 401 the Library's existing reauthentication live region ("Sign in again to view your library.") is the only announcement: one labelled semantics node, present only once exposed, and no explicit announcement. Nothing is announced while covered.

#### Scenario: A direct 401

- **WHEN** the viewer closes with no route above it by a 401 while the Library is valid
- **THEN** exactly one reauthentication live-region node is present, no explicit announcement is made, and "Preview closed" is not

#### Scenario: A 401 under a cover

- **WHEN** the viewer is dismissed by a 401 while another route covers it, and that route later pops onto a valid, top Library
- **THEN** the reauthentication message is built but not exposed and nothing is announced while covered, and at the pop exactly one live-region node is exposed with no explicit announcement

### Requirement: The full viewer reconciles with this layer when it ships

This layer SHALL close on a typed 404 `urn:stube:problem:not-found`. The full viewer of mobile-apps task 20.1 moves on to the next item in its test `deleted_while_open_moves_to_next`. When 20.1 ships it supersedes this layer's behavior and its 2x cap, and it SHALL reconcile this specification in that change rather than diverge silently.

#### Scenario: Different not-found handling is intentional

- **WHEN** the current asset answers a typed 404 `urn:stube:problem:not-found` in this viewer
- **THEN** the viewer closes and does not move on, which differs from the full viewer by design until 20.1 reconciles it
