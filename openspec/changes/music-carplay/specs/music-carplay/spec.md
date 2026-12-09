## Purpose

Lets drivers browse their Stube Music library and control the iPhone's playback from CarPlay while using the same queue and household as the phone app.

## ADDED Requirements

### Requirement: In-car browsing uses the active household

Stube Music SHALL provide native album and track browsing from the active household and SHALL present lists within the vehicle's limits. Selecting a track SHALL start its album queue at that track. Browsing and playback SHALL work while the configured phone is locked after first unlock. If sign-in or setup is required, the car SHALL show a status without asking the driver to handle the phone.

#### Scenario: Browse while the phone is locked

- **WHEN** a signed-in driver opens Music from CarPlay before opening the phone scene and selects the second track of a visible album
- **THEN** the car shows the visible tracks within the vehicle's list limits and playback starts at the second track in the same album queue the phone app shows

#### Scenario: A household or item denies access

- **WHEN** a browse, artwork, or play action receives 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found` for its target
- **THEN** the affected rows, artwork, and audio are withheld, and a denied selection does not replace the current queue

#### Scenario: No usable sign-in

- **WHEN** the phone has no active sign-in or refresh and retry still return 401 `urn:stube:problem:unauthenticated`
- **THEN** the car shows a sign-in-required state without exposing library rows, metadata, or playback controls for the former session

### Requirement: Now Playing controls the phone session

The car SHALL show the active item's title, artist, available artwork, elapsed time, duration, and play state in system Now Playing. Play, pause, next, previous, and seek where supported SHALL act on the same session and queue as the phone controls. Playback SHALL start when audio is ready even if artwork is pending.

#### Scenario: A steering-wheel command advances one item

- **WHEN** the driver presses a supported next-track button while Stube Music is playing
- **THEN** the shared queue advances exactly once, phone and car show the same track and position, and artwork is updated only if it belongs to that track

#### Scenario: Access changes during playback

- **WHEN** the user signs out, switches server, account, or household, or the app learns that access to the current track is denied
- **THEN** the affected playback stops, prior metadata and artwork disappear, and pending commands and artwork for the invalid context are discarded

### Requirement: Reconnection preserves playback state

CarPlay SHALL reattach to a live phone session with its current queue, item, position, and play state. If the route is lost, the phone SHALL pause at the current position. If the app process was lost, it SHALL restore only entries valid for the active context and SHALL restore paused. Connection alone SHALL NOT start audio.

#### Scenario: Reconnect after a cable disconnect

- **WHEN** the audio route is lost and CarPlay reconnects to the still-running phone app
- **THEN** the car shows the same queue and paused position, and one explicit play command resumes that session once

#### Scenario: Cold reconnect after a change of access

- **WHEN** the app process restarts and the saved current track now returns 404 `urn:stube:problem:not-found`
- **THEN** the denied track and its metadata are omitted and the remaining eligible queue is restored paused

#### Scenario: Audio interruption

- **WHEN** a call interrupts an actively playing song and iOS allows resumption after the call
- **THEN** the same track resumes from its interrupted position only if the session remains eligible and the user has not paused or changed playback in the meantime

### Requirement: Offline playback obeys the phone's download policy

When the server is unreachable, CarPlay SHALL offer only complete downloads the phone session permits for offline playback. If no eligible download can play, the car SHALL show an offline state and preserve the queue for retry. An HTTP problem response SHALL follow its own error handling. When connectivity returns, the app SHALL revalidate cached access before using it for online browsing or playback.

#### Scenario: Network drops with a completed download

- **WHEN** the server becomes unreachable and the driver selects a complete, eligible download
- **THEN** the phone plays the local file through the same session and the car shows its Now Playing state

#### Scenario: Only partial or inaccessible downloads are present

- **WHEN** the phone is offline and the only cached media belongs to another household, has a known access denial, or is incomplete
- **THEN** the car exposes none of that media or its metadata and shows the offline state with the current context's queue available for retry

#### Scenario: The source is unavailable while online

- **WHEN** streaming returns 503 `urn:stube:problem:music:source-unavailable` with `Retry-After`
- **THEN** the car shows the source-unavailable state, preserves the queue, and enables retry no sooner than the indicated delay
