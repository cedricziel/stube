## ADDED Requirements

### Requirement: Browse and play household media
The tvOS app SHALL allow remote browsing of authorized Photos albums and Music tracks and SHALL display still previews and play compatible videos and tracks.

#### Scenario: Choose household media
- **WHEN** a member connects with Photos and Music read scopes
- **THEN** they can page through albums, open a still or play a video, return and play a track

#### Scenario: Access refused
- **WHEN** a list, preview or playback read returns 401 `urn:stube:problem:unauthenticated` or 403 `urn:stube:problem:forbidden`
- **THEN** the app discards the session and displays no household content

#### Scenario: Leave the TV
- **WHEN** the viewer disconnects or backgrounds the app
- **THEN** playback stops and the TV clears visible media. Only a backgrounded session can resume through renewal

### Requirement: Internal Apple TV beta
The signed archive workflow SHALL offer an internal tvOS TestFlight build on Xcode 27.

#### Scenario: Explicit upload
- **WHEN** a maintainer selects tv, a release version and TestFlight on a manual main run
- **THEN** Fastlane signs and uploads the tvOS build for internal testing

#### Scenario: Missing opt-in
- **WHEN** a TV upload is requested on another branch or without TestFlight enabled
- **THEN** the workflow does not upload a build

### Requirement: Sign in with a phone
The TV SHALL discover same-origin HTTPS device authorization and token endpoints, display a QR code and short code, and renew approved access serially.

#### Scenario: Approve on a phone
- **WHEN** a member approves the displayed code
- **THEN** the TV saves the refresh credential before opening only the granted libraries and observes polling delays, slow-down and Retry-After

#### Scenario: Refused or expired
- **WHEN** authorization is refused or the code expires
- **THEN** the TV explains the outcome and waits for an explicit new attempt

#### Scenario: End access
- **WHEN** the server rejects renewal or the member signs out
- **THEN** the TV forgets credentials, keeps the address and attempts server revocation for local sign-out

#### Scenario: Temporary failure
- **WHEN** renewal cannot reach the server
- **THEN** the member can retry without losing the saved credential

### Requirement: Browse an album with the remote
The TV SHALL let a viewer see the focused album cover and view loaded still photos in order without returning to the grid between photos.

#### Scenario: Focus an album
- **WHEN** a viewer moves between albums
- **THEN** the featured cover, title and visible item count follow focus and a missing cover never shows another album's image

#### Scenario: Move between photos
- **WHEN** the viewer opens a still and presses Left or Right
- **THEN** the viewer moves one loaded still in that direction, skipping videos without wrapping, and Back returns to the last viewed item in the album

#### Scenario: Play a slideshow
- **WHEN** the viewer presses Play/Pause on a still
- **THEN** automatic advance toggles and stops at the last loaded still or when leaving the viewer. Videos remain playable from the album grid.

#### Scenario: Replay a finished slideshow
- **WHEN** the viewer is at the last of two or more loaded stills and presses Play/Pause
- **THEN** the slideshow restarts from the first loaded still with a full interval after it appears, while Left and Right still do not wrap, videos stay skipped and single or empty albums stay unchanged

#### Scenario: Replay cue at the last photo
- **WHEN** the viewer reaches the last of two or more loaded stills
- **THEN** the visual cue and the VoiceOver action both name Replay slideshow

#### Scenario: Slow preview
- **WHEN** a slideshow is waiting for an image
- **THEN** its six-second interval starts when the current photo or its unavailable message appears. A previous photo finishing late cannot start the timer.

#### Scenario: Browse with VoiceOver
- **WHEN** the visual cue fades
- **THEN** the viewer retains accessible photo position, playback state and supported actions, distinguishing the last photo from paused playback and offering Replay slideshow at the last photo

### Requirement: See what this TV can open
The TV SHALL show its server, its approved libraries and the app version on Account without requesting further access.

#### Scenario: Open Account
- **WHEN** a signed-in viewer opens Account
- **THEN** the TV shows the server address, each library as available or not available, the app version and that anyone using the TV can open the available libraries

#### Scenario: Confirm sign-out
- **WHEN** the viewer selects Sign out
- **THEN** the TV asks first, and only a confirmed sign-out forgets the credentials and returns to the sign-in screen
