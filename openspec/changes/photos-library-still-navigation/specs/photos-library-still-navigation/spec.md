# Spec Delta: photos-library-still-navigation

## Purpose

Defines an online, memory-only still viewer opened from the Library still preview: adjacent navigation inside the opened month, 2x zoom of the preview rendition, and a stable return position. It builds on photos-online-library task 3.1 and leaves the full viewer to mobile-apps task 20.1.

## ADDED Requirements

### Requirement: Library still viewer uses only the authenticated preview rendition

The Photos app SHALL open a still viewer from the Library still preview. It SHALL fetch only the existing `preview` rendition (`PhotosApi.getAssetThumbnail`, variant `preview`, the asset's current `thumb_v`) through the active account-bound `AccountSession`. It SHALL NOT fetch the original, play video or motion, show Live Photo, offer an info sheet, a Files link, sharing, selection or edits, store anything offline, or rely on any new server route, MCP tool or authorization rule.

#### Scenario: Open a still from the Library

- **WHEN** a signed-in person activates a still photo in the Library
- **THEN** the viewer requests only that asset's `preview` rendition with its current `thumb_v` through the active account session, and makes no original, thumbnail, motion or other request

#### Scenario: Viewer offers no out-of-scope action

- **WHEN** the viewer is open on a still
- **THEN** it shows no info, Files link, share, select, edit, video or download control, and exposes none to assistive technology

#### Scenario: Open is refused for a non-account session

- **WHEN** the current session is not the active signed-in account session
- **THEN** no viewer opens, no preview request is made, and no retained account data is shown

### Requirement: Previous and Next follow the displayed order within the opened month

The viewer SHALL move between the still photos of the opened asset's month body as currently retained, in the Library's displayed order (newest first). Previous SHALL move to the entry before the current one and Next to the entry after it. The viewer SHALL NOT move into another month. At an end, the matching control SHALL be absent.

#### Scenario: Move to the next photo

- **WHEN** the person activates Next on the third of 42 stills in the month
- **THEN** the viewer shows the fourth still in displayed order and requests only that asset's `preview`

#### Scenario: A month with one still

- **WHEN** the month body holds exactly one still
- **THEN** neither Previous nor Next is shown

#### Scenario: Videos are skipped

- **WHEN** the displayed order contains a video between two stills
- **THEN** Next and Previous pass over the video

#### Scenario: Navigation does not cross months

- **WHEN** the person is on the last still of a month and an older month exists
- **THEN** the viewer does not load or show the older month, and cross-month navigation remains a follow-up

#### Scenario: A neighbor loses access before it opens

- **WHEN** the person activates Next and the sibling's `preview` answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the viewer shows the unavailable notice for that sibling, quarantines it from the retained month, and offers Back plus Previous and Next to the remaining stills

### Requirement: Navigation is announced and never depends on a gesture

Previous and Next SHALL be buttons with accessible names. The viewer SHALL announce its position, such as "Photo 3 of 42", counting the stills of the retained month, and SHALL announce each edge it reaches. Horizontal swipe SHALL navigate only at 1x zoom.

#### Scenario: Announce the position

- **WHEN** the viewer shows the fourth of 42 stills
- **THEN** it announces "Photo 4 of 42" and the position is exposed to assistive technology with the month heading

#### Scenario: Reach the end of the month

- **WHEN** the person moves to the last still in the retained month body
- **THEN** Next is absent, the viewer announces "Last photo in this month", and focus moves to the position label

#### Scenario: Reach the first still

- **WHEN** the person moves to the first still in the retained month body
- **THEN** Previous is absent and the viewer announces "First photo in this month"

#### Scenario: Buttons work without gestures

- **WHEN** the person uses only assistive technology or keyboard focus
- **THEN** Previous, Next and Back are reachable, have accessible names, and move the viewer

#### Scenario: Swipe only at 1x

- **WHEN** the person swipes horizontally at 1x zoom
- **THEN** the viewer moves to the adjacent still, and while zoomed the same drag pans the image and does not navigate

### Requirement: Zoom is capped at 2x of the preview rendition

The viewer SHALL support pinch and double-tap zoom up to 2x of the preview rendition and SHALL NOT fetch the original at any scale. Double-tap or a labeled Reset control SHALL restore 1x. Navigating SHALL reset zoom. Loading the original past 2x remains with mobile-apps task 20.1, which replaces this cap and reuses this viewer, so the two requirements do not contradict.

#### Scenario: Zoom in and reset

- **WHEN** the person pinches or double-taps to zoom, then double-taps or activates Reset
- **THEN** the scale never exceeds 2x, the preview is the only rendition requested, and 1x is restored

#### Scenario: Pinch past 2x

- **WHEN** the person pinches beyond 2x
- **THEN** the scale stays at 2x and no original or other rendition is requested

#### Scenario: Navigation resets zoom

- **WHEN** the person is zoomed and moves to another still
- **THEN** the new still is shown at 1x

#### Scenario: Access is lost while zoomed

- **WHEN** the current preview is zoomed and its asset is revoked or its session ends
- **THEN** the zoomed image, its decoded entry and its semantics are cleared immediately, and no stale pixels are shown at any scale

### Requirement: Fetching and memory are bounded to one preview

The viewer SHALL keep at most one preview request in flight, cancel or discard the previous request when it navigates, and SHALL NOT prefetch. Exactly one preview's bytes and one decoded image-cache entry SHALL be live at a time. They SHALL be evicted on navigation, Back, denial, session or account change, and disposal. The viewer SHALL write nothing to disk.

#### Scenario: Rapid navigation keeps one request

- **WHEN** the person activates Next several times before the first response arrives
- **THEN** each move cancels or discards the earlier request, at most one request is in flight, and only the last asset's preview is displayed

#### Scenario: No prefetch

- **WHEN** a still is displayed
- **THEN** the viewer makes no request for its neighbors until the person moves to them

#### Scenario: One decoded entry at a time

- **WHEN** the person moves from one still to another
- **THEN** the previous still's bytes are released and its decoded image-cache entry is evicted, so exactly one preview's bytes and one decoded entry are live

#### Scenario: Memory only

- **WHEN** the person views, navigates, zooms or leaves the viewer
- **THEN** no preview bytes or decoded image are written to durable storage

#### Scenario: A rate-limited sibling is not requested early

- **WHEN** the person moves to a still whose preview was answered `429 urn:stube:problem:rate-limited` with a `Retry-After` that has not elapsed
- **THEN** the viewer shows the rate-limited state without a request, and retries only after the deadline

#### Scenario: A late body arrives after navigation

- **WHEN** a response body for an earlier still completes after the person moved on, left the viewer, or access was lost
- **THEN** its bytes are discarded without being displayed, cached or announced

### Requirement: A denied or missing current asset is quarantined

The viewer SHALL apply the rules of mobile-apps task 38.1 and photos-online-library task 3.1 to the current asset. A 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` SHALL clear its bytes, quarantine it from the retained Library, and show an unavailable notice with Back and, when siblings remain, Previous and Next. A 404 `urn:stube:problem:derivative-unavailable` SHALL keep the asset and offer Retry with no fallback rendition.

#### Scenario: The current asset is no longer visible

- **WHEN** the current preview answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the viewer clears the bytes and decoded image, quarantines that asset so it has no tile, semantics, thumbnail request or reopen action, shows an unavailable notice with Back, offers Previous and Next to the remaining neighbors, and does not advance on its own

#### Scenario: The last remaining still is revoked

- **WHEN** the current asset is denied and no other still remains in the month
- **THEN** the viewer shows the unavailable notice with Back only

#### Scenario: Preview derivative is not ready

- **WHEN** the current preview answers 404 `urn:stube:problem:derivative-unavailable`
- **THEN** the asset stays in the Library, the viewer shows Retry for the same `preview`, and requests no thumbnail, original or motion rendition

#### Scenario: Retry succeeds after derivative-unavailable

- **WHEN** the person activates Retry and the same `preview` request succeeds
- **THEN** the still is displayed at 1x with the position announced

### Requirement: Session loss and stale responses clear the viewer

A 401 `urn:stube:problem:unauthenticated` SHALL show the existing reauthentication state without signing out. Session, account or refresh-generation change and Library access loss SHALL close or clear the viewer immediately. Late responses and body completions SHALL be discarded, and the viewer SHALL NOT infer access from status alone.

#### Scenario: Session expires while viewing

- **WHEN** a viewer request answers 401 `urn:stube:problem:unauthenticated`
- **THEN** the viewer closes, the Library shows its existing reauthentication state, and no account is signed out or changed

#### Scenario: Account changes while viewing

- **WHEN** the active `AccountSession` changes, its refresh generation changes, or Library access is lost while the viewer is open or loading
- **THEN** the viewer immediately clears its bytes, decoded image, paint and semantics and closes, and every late old-session success or error is discarded

#### Scenario: Month body replaced while viewing

- **WHEN** a revalidation replaces the accepted month body the viewer navigates
- **THEN** the viewer closes through the existing ownership signal and shows no stale sibling

#### Scenario: A late error after navigation is ignored

- **WHEN** an error for a previous asset completes after the person moved to another
- **THEN** it cannot quarantine an asset, change the current state, or be announced

### Requirement: Back without navigation restores the exact offset and source tile

When the person opens a still, optionally zooms it, and returns with Back without using Previous or Next while the opened asset remains authorized, the Library SHALL restore the exact original scroll offset, return focus to the same source tile, retain month data, and make no bucket or thumbnail request.

#### Scenario: Open, zoom and go Back

- **WHEN** the person opens a still, zooms it, resets or leaves it zoomed, and activates Back without using Previous or Next
- **THEN** the Library shows the exact original scroll offset, focus is on the same source tile, and no bucket or thumbnail request is made

### Requirement: Back after navigation reveals the last-viewed tile

When the person returns with Back after Previous or Next and the last-viewed asset remains authorized, the Library SHALL keep the original offset if that asset's tile is visible there, and otherwise scroll by the minimum needed to reveal it. Focus SHALL return to that tile, and no bucket or thumbnail request SHALL be made.

#### Scenario: Back to a visible tile

- **WHEN** the person moves to a neighbor whose tile is visible at the original offset and activates Back
- **THEN** the scroll offset is unchanged, focus is on that neighbor's tile, and no bucket or thumbnail request is made

#### Scenario: Back to a tile that scrolled away

- **WHEN** the person moves several stills so that the last-viewed tile is outside the viewport and activates Back
- **THEN** the list scrolls the minimum needed to reveal that tile, month data is retained without a refetch, and focus is on that tile

### Requirement: Back after access loss restores no focus to a removed tile

When the opened or last-viewed asset lost access, by 403 or 404 quarantine, session or account change, refresh-generation change, or Library access loss, Back SHALL restore no focus to the removed tile. The Library SHALL NOT announce, label or disclose that asset's metadata, bytes or position, and SHALL move focus to a stable neutral target, the retained month's heading. On a session or account change the Library SHALL follow its existing clear and reset rules.

#### Scenario: Back after the asset was denied

- **WHEN** the opened or last-viewed asset was quarantined by 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` and the person activates Back
- **THEN** no tile, semantics label or announcement exists for it, no scroll targets its former position, and focus is on the month heading

#### Scenario: Back after session, account or generation change

- **WHEN** the active `AccountSession` or its refresh generation changed, or Library access was lost, while the viewer was open
- **THEN** the Library follows its clear and reset rules, shows no stale tile, scroll anchor or focus target from the previous session, and announces nothing about the removed asset
