# Spec Delta: photos-library-still-navigation

## Purpose

Defines an online, memory-only still viewer opened from the Library still preview: adjacent navigation inside the opened month, 2x preview zoom and a stable return position. It builds on photos-online-library task 3.1 and leaves the full viewer to mobile-apps task 20.1.

## ADDED Requirements

### Requirement: Library still viewer uses only the authenticated preview rendition

The Photos app SHALL open a still viewer from the Library still preview. It SHALL fetch only the existing `preview` rendition (`PhotosApi.getAssetThumbnail`, variant `preview`, the asset's current `thumb_v`) through the active account-bound `AccountSession`. It SHALL NOT fetch the original, play video or motion, show Live Photo, offer an info sheet, a Files link, sharing, selection or edits, store anything offline, or rely on any new server route, MCP tool or authorization rule.

#### Scenario: Open a still from the Library

- **WHEN** a signed-in person activates a still photo in the Library
- **THEN** the viewer requests only that asset's `preview` rendition with its current `thumb_v` through the active account session, and makes no original, thumbnail, motion or other request

#### Scenario: Viewer offers no out-of-scope action

- **WHEN** the viewer is open on a still
- **THEN** it shows no info, Files link, share, select, edit, video or download control, and exposes none to assistive technology

### Requirement: Previous and Next follow the displayed order within the opened month

The viewer SHALL move between the available still photos of the opened asset's month body as currently retained, in the order the Library grid renders after day grouping, which is newest first. Previous SHALL move to the entry before the current one and Next to the entry after it. Each control SHALL appear only when an available still exists in its direction, and availability and count SHALL be rechecked against the retained month on every move. The viewer SHALL NOT move into another month.

#### Scenario: Move to the next photo

- **WHEN** the person activates Next on the third of 42 stills in the month
- **THEN** the viewer shows the fourth still in displayed order and requests only that asset's `preview`

#### Scenario: A month with one still

- **WHEN** the month body holds exactly one available still
- **THEN** neither Previous nor Next is shown

#### Scenario: Non-adjacent same-day items follow the rendered grid

- **WHEN** the loader order is a morning photo, an item from another day, then an evening photo of the first day, and the grid renders both photos of the first day together
- **THEN** Next from the morning photo shows the evening photo, as the grid presents them, and the position follows the rendered order

#### Scenario: Videos are skipped

- **WHEN** the displayed order contains a video between two stills
- **THEN** Next and Previous pass over the video

#### Scenario: Navigation does not cross months

- **WHEN** the person is on the last still of a month and an older month exists
- **THEN** the viewer does not load or show the older month, and cross-month navigation remains a follow-up

#### Scenario: A neighbor loses access before it opens

- **WHEN** the person activates Next and the sibling's `preview` answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the viewer shows the unavailable notice, quarantines that sibling, and offers Back plus each of Previous and Next that has an available still in its direction

#### Scenario: A quarantine at an endpoint removes that control

- **WHEN** a quarantine leaves no available still after the current position, or none before it
- **THEN** the matching control is absent and the edge is announced, while the control on the other side still appears if a still remains there

#### Scenario: A sibling is lost while another still is shown

- **WHEN** a thumbnail denial elsewhere in the Library quarantines a sibling of the displayed still
- **THEN** the next move recomputes availability and count from the retained month, and no control targets the removed sibling

### Requirement: Navigation is announced and never depends on a gesture

Previous and Next SHALL be buttons with accessible names. The viewer SHALL announce its position, such as "Photo 3 of 42", counting the available stills of the retained month, and SHALL announce each edge it reaches. Horizontal swipe SHALL navigate only at 1x zoom. An unavailable-photo notice SHALL NOT state or imply the removed item's position or the old count.

#### Scenario: Announce the position

- **WHEN** the viewer shows the fourth of 42 stills
- **THEN** it announces "Photo 4 of 42" and exposes the position to assistive technology with the month heading

#### Scenario: Reach an end of the month

- **WHEN** the person moves to the last or first available still in the retained month body
- **THEN** the matching Next or Previous is absent, the viewer announces "Last photo in this month" or "First photo in this month", and focus moves to the position label

#### Scenario: Unavailable notice discloses no position

- **WHEN** the current asset is denied and the unavailable notice is shown
- **THEN** the viewer announces "This photo is unavailable" with no position or count, and announces the new "Photo N of M" only after the person moves to another still

#### Scenario: Focus moves to a surviving control

- **WHEN** a focused control disappears because Next or Previous reached an end, Reset left zoom, or the last denial removed the remaining stills
- **THEN** focus moves to the opposite navigation control if it is present, otherwise to the position label or, for Reset and for the last denial, to the image and to Back respectively, and never to nothing

#### Scenario: Keyboard operation

- **WHEN** the person uses Tab, Shift+Tab, Enter and Space
- **THEN** focus order is Back, the image, Previous, Next, Reset when shown, and Enter or Space on a focused control activates it

#### Scenario: Swipe only at 1x

- **WHEN** the person swipes horizontally at 1x zoom
- **THEN** the viewer moves to the adjacent still, and while zoomed the same drag pans the image and does not navigate

### Requirement: Zoom is capped at 2x of the preview rendition

The viewer SHALL support pinch and double-tap zoom up to 2x of the preview rendition and SHALL NOT fetch the original at any scale. Double-tap or a labeled Reset control SHALL restore 1x; Reset SHALL appear and be announced only while the scale is above 1x. Navigating SHALL reset zoom. Loading the original past 2x remains with mobile-apps task 20.1, which replaces this cap and reuses this viewer, so the two requirements do not contradict.

#### Scenario: Zoom in and reset

- **WHEN** the person pinches or double-taps to zoom, then double-taps or activates Reset
- **THEN** the scale never exceeds 2x, the preview is the only rendition requested, and 1x is restored

#### Scenario: Reset appears only while zoomed

- **WHEN** the viewer is at 1x, then zoomed above 1x, then restored to 1x
- **THEN** Reset is absent and not announced at 1x, present and announced while zoomed, and absent again after the reset

#### Scenario: Reset hands focus to the image

- **WHEN** Reset has focus and the person activates it
- **THEN** zoom returns to 1x, Reset disappears, and focus moves to the image

#### Scenario: Pinch past 2x

- **WHEN** the person pinches beyond 2x
- **THEN** the scale stays at 2x and no original or other rendition is requested

#### Scenario: Navigation resets zoom

- **WHEN** the person is zoomed and moves to another still
- **THEN** the new still is shown at 1x and Reset is absent

#### Scenario: Access is lost while zoomed

- **WHEN** the current preview is zoomed and its asset is revoked or its session ends
- **THEN** the zoomed image, its decoded entry and its semantics are cleared immediately, and no stale pixels are shown at any scale

### Requirement: Fetching and memory are bounded to at most one preview

The viewer SHALL keep at most one preview request in flight, cancel or discard the superseded request when it navigates, and SHALL NOT prefetch. At most one preview byte buffer and one decoded image-cache entry SHALL be live; both SHALL be zero while loading, after denial, and after disposal. They SHALL be evicted on navigation, Back, denial, session or account change, and disposal. The viewer SHALL write nothing to disk.

#### Scenario: Rapid navigation keeps one request

- **WHEN** the person activates Next several times before the first response arrives
- **THEN** each move cancels or discards the earlier request, at most one request is in flight, and only the last asset's preview is displayed

#### Scenario: No prefetch

- **WHEN** a still is displayed
- **THEN** the viewer makes no request for its neighbors until the person moves to them

#### Scenario: At most one decoded entry

- **WHEN** the person moves from one still to another
- **THEN** the previous still's bytes are released and its decoded image-cache entry is evicted, so at most one buffer and one decoded entry are live

#### Scenario: Denial and disposal drop memory to zero

- **WHEN** the current asset is denied, or the viewer is disposed
- **THEN** no preview bytes and no decoded image-cache entry remain live

#### Scenario: Memory only

- **WHEN** the person views, navigates, zooms or leaves the viewer
- **THEN** no preview bytes or decoded image are written to durable storage

#### Scenario: A late body arrives after navigation

- **WHEN** a response body for an earlier still completes after the person moved on, left the viewer, or access was lost
- **THEN** its bytes are discarded without being displayed, cached or announced

### Requirement: A result applies only to the request that owns the current asset and route

A viewer result, success or error, SHALL apply only if its request still owns the current asset and its own route. A denial for a preview whose route is covered by another route SHALL remove only that route's state and SHALL NOT affect the covering route. A denial of an unrelated month or sibling, including an external removal by refresh, SHALL keep the current preview.

#### Scenario: A covered preview is denied

- **WHEN** a preview route covered by another route answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** only that route's bytes, decoded entry and asset quarantine change, and the covering route and its preview are unaffected

#### Scenario: Unrelated denial keeps the preview

- **WHEN** an unrelated month or a sibling is denied or removed by a refresh, and later the current asset's rendition is lost
- **THEN** the current preview stays until the loss and is hidden on the first frame after it

### Requirement: Viewer chrome keeps Back and the Still preview title and handles system Back and Escape

The viewer SHALL keep the leading "Back to Library" control and the "Still preview" title. Previous, Next and Reset SHALL sit inside the safe area, use the shared minimum interactive size from tokens, and not overlap the image controls or each other at 390dp or 320dp. System Back and Escape SHALL behave exactly like the Back control.

#### Scenario: Chrome is kept

- **WHEN** the viewer opens
- **THEN** the "Back to Library" control and the "Still preview" title are shown as in 3.1

#### Scenario: Controls fit the safe area

- **WHEN** the viewer is laid out at 390dp and at 320dp short height
- **THEN** Previous, Next and Reset are inside the safe area, at least the token minimum size, and clear of each other

#### Scenario: System Back and Escape equal Back

- **WHEN** the person uses system Back or Escape
- **THEN** the viewer closes through the same path as the Back control and applies the same return case

### Requirement: A rate limit holds every viewer preview request

A `429 urn:stube:problem:rate-limited` with a `Retry-After` on any viewer preview request SHALL hold all viewer preview requests for the active account until it expires, including after the person moves to another still. The viewer SHALL show the rate-limited state meanwhile and SHALL issue exactly one request after the deadline when the person retries.

#### Scenario: Moving does not bypass a rate limit

- **WHEN** a preview for asset A answers 429 with a `Retry-After` that has not elapsed, the person moves to asset B, and later the deadline passes and the person retries
- **THEN** no request for B is made before the deadline, the rate-limited state is shown for B, and exactly one request for B is made after it

#### Scenario: A rate limit does not cross accounts

- **WHEN** the active account changes while a rate-limit hold is pending
- **THEN** the hold is cleared with the old account's other Library state and the new account's requests are not held

### Requirement: A denied or missing current asset is quarantined

The viewer SHALL apply mobile-apps task 38.1 and photos-online-library task 3.1 to the current asset. A 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` SHALL clear its bytes, quarantine it, and keep the viewer open on an unavailable notice with Back and each of Previous and Next that has an available still. A 404 `urn:stube:problem:derivative-unavailable` SHALL keep the asset and offer Retry with no fallback.

#### Scenario: The current asset is no longer visible

- **WHEN** the current preview answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the viewer clears the bytes and decoded image, quarantines that asset so it has no tile, semantics, thumbnail request or reopen action, shows an unavailable notice with Back, offers only the Previous and Next that have an available still in their direction, and does not advance on its own

#### Scenario: The last remaining still is revoked

- **WHEN** the current asset is denied and no other still remains in the month
- **THEN** the viewer shows the unavailable notice with Back only

#### Scenario: Preview derivative is not ready

- **WHEN** the current preview answers 404 `urn:stube:problem:derivative-unavailable`
- **THEN** the asset stays in the Library, the viewer shows Retry for the same `preview`, and requests no thumbnail, original or motion rendition

### Requirement: Session loss, body replacement and stale responses close the viewer

A 401 `urn:stube:problem:unauthenticated` SHALL show the existing reauthentication state without signing out. Session, account or refresh-generation change and Library access loss SHALL close the viewer immediately. A refresh that removes the current asset's rendition from the retained month SHALL also close it; quarantining an item and refreshes that keep it SHALL NOT. Late responses and body completions SHALL be discarded, and the viewer SHALL NOT infer access from status alone.

#### Scenario: Session expires while viewing

- **WHEN** a viewer request answers 401 `urn:stube:problem:unauthenticated`
- **THEN** the viewer closes, the Library shows its existing reauthentication state, and no account is signed out or changed

#### Scenario: Account changes while viewing

- **WHEN** the active `AccountSession` or its refresh generation changes while the viewer is open or loading
- **THEN** the viewer immediately clears its bytes, decoded image, paint and semantics and closes, and every late old-session success or error is discarded

#### Scenario: Library access is lost while viewing

- **WHEN** a Library request answers 403 `urn:stube:problem:forbidden` for the library while the viewer is open
- **THEN** the viewer clears and closes immediately and shows no stale sibling

#### Scenario: Refresh removes the current asset

- **WHEN** a revalidation replaces the month body and the current asset or its `thumb_v` is absent from it
- **THEN** the viewer hides the image on the first frame, closes through the existing ownership signal, and shows no stale sibling

#### Scenario: Refresh keeps the current asset

- **WHEN** a revalidation replaces the month body and the current asset with its `thumb_v` is still in it
- **THEN** the viewer stays open and recomputes siblings and count on the next move

#### Scenario: Quarantine does not close the viewer

- **WHEN** a denied item is removed from the accepted month by the viewer itself
- **THEN** the viewer stays open, because only losing the current asset's rendition by an external refresh closes it

#### Scenario: A late error after navigation is ignored

- **WHEN** an error for a previous asset completes after the person moved to another
- **THEN** it cannot quarantine an asset, change the current state, or be announced

### Requirement: Back without navigation restores the exact offset and source tile

When the person opens a still, optionally zooms it, and returns with Back without using Previous or Next while the opened asset remains authorized, the Library SHALL keep the exact original scroll offset, which 3.1 already does, and SHALL return focus to the same source tile, which is new behavior. It SHALL retain month data and make no bucket request and no reload of retained thumbnails.

#### Scenario: Open, zoom and go Back

- **WHEN** the person opens a still, zooms it, resets or leaves it zoomed, and activates Back without using Previous or Next
- **THEN** the Library shows the exact original scroll offset, focus is on the same source tile, and no bucket request or reload of retained thumbnails occurs

### Requirement: Back after navigation reveals the last-viewed tile

When the person returns with Back after a successful move to an authorized still, that still is the last-viewed tile, even if an earlier asset was denied. Visible means inside the viewport excluding app bars and system insets. The Library SHALL keep the original offset if the tile is visible there, and otherwise scroll to the nearest edge within 1dp. Focus SHALL return to that tile. Retained month data and cached thumbnails SHALL NOT reload.

#### Scenario: Back to a visible tile

- **WHEN** the person moves to a neighbor whose tile is visible at the original offset and activates Back
- **THEN** the scroll offset is unchanged, focus is on that neighbor's tile, and no bucket request is made

#### Scenario: Back to a tile that scrolled away

- **WHEN** the person moves several stills so that the last-viewed tile is outside the viewport and activates Back
- **THEN** the list scrolls the minimum needed to reveal that tile, month data is retained without a refetch, and focus is on that tile

#### Scenario: Reveal survives later layout

- **WHEN** variable-height day headings between the viewport and the tile are not yet built when the reveal starts
- **THEN** the reveal runs again after layout until the tile lies inside the visible area within 1dp, and focus is set only then

#### Scenario: Revealing a new tile requests only its own thumbnail

- **WHEN** the return reveals a tile whose thumbnail the Library has not cached
- **THEN** the normal first thumbnail request for that newly visible tile may occur, and no retained month data or cached thumbnail reloads

#### Scenario: Denied first, then a successful move

- **WHEN** the opened asset A was denied, the person moved to authorized B, and then activates Back
- **THEN** Back targets B under this requirement, not the neutral target, and A has no tile or announcement

### Requirement: Back from an unavailable item or after access loss restores no stale focus

Back from an unavailable item SHALL focus the retained month heading, or the current safe Library status or heading when none exists, and disclose nothing about the item. The heading SHALL be programmatically focusable and never a permanent tab stop. After session, account or generation change or Library access loss, the Library SHALL follow its clear and reset rules and restore no tile, anchor or focus from the old session.

#### Scenario: Back while an unavailable item is shown

- **WHEN** the person activates Back while the unavailable notice for a quarantined asset is shown
- **THEN** no tile, semantics label or announcement exists for it, no scroll targets its former position, and focus is on the retained month heading, or on the safe Library status or heading when the heading is absent

#### Scenario: Back after a 401 or from a status-only state

- **WHEN** the viewer closed on 401 `urn:stube:problem:unauthenticated`, or the Library now shows only a status such as reauthentication
- **THEN** focus goes to that status's heading or first actionable control, and no month heading or tile is focused

#### Scenario: Back after session, account or generation change

- **WHEN** the active `AccountSession` or its refresh generation changed, or Library access was lost, while the viewer was open
- **THEN** the Library follows its clear and reset rules, shows no stale tile, scroll anchor or focus target from the previous session, and announces nothing about the removed asset

### Requirement: The full viewer reconciles with this layer when it ships

This layer SHALL stay put with an unavailable notice when the current asset answers 404 `urn:stube:problem:not-found`. The full viewer of mobile-apps task 20.1 moves on to the next item in its test `deleted_while_open_moves_to_next`. When 20.1 ships it supersedes this layer's stay-put behavior and its 2x cap, and it SHALL reconcile this specification in that change rather than diverge silently.

#### Scenario: Different not-found handling is intentional

- **WHEN** the current asset answers 404 `urn:stube:problem:not-found` in this viewer
- **THEN** the viewer stays on the unavailable notice and does not move on, which differs from the full viewer by design until 20.1 reconciles it
