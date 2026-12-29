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
- **THEN** playback stops and returning requires a new connection

### Requirement: Internal Apple TV beta
The signed archive workflow SHALL offer an internal tvOS TestFlight build on Xcode 27.

#### Scenario: Explicit upload
- **WHEN** a maintainer selects tv, a release version and TestFlight on a manual main run
- **THEN** Fastlane signs and uploads the tvOS build for internal testing

#### Scenario: Missing opt-in
- **WHEN** a TV upload is requested on another branch or without TestFlight enabled
- **THEN** the workflow does not upload a build
