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
