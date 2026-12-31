## ADDED Requirements

### Requirement: Show track artwork in the Music list

The Apple TV app SHALL display each authorized track's album cover, title, artist and album title in the Music list using the existing `GET /api/music/v1/artwork/{id}` endpoint, while preserving title order, paging, granted scopes and AVKit playback.

#### Scenario: Show cover and track details

- **WHEN** a member with `music:read` opens Music and a track's album names an artwork ID visible to that caller
- **THEN** the track card shows the album cover alongside the track title, artists and album title in title order

#### Scenario: Missing artwork

- **WHEN** a track has no album artwork or the artwork read answers HTTP 404
- **THEN** the card shows a placeholder and still displays the track title, artists and album title

#### Scenario: Blank track metadata

- **WHEN** a track has a blank or whitespace-only title, artist or album
- **THEN** displayed strings are trimmed, a blank title falls back to the source file name and then localized "Untitled", blank artist credits are dropped, and empty artist or album lines are not rendered

#### Scenario: Access refused

- **WHEN** the artwork read returns HTTP 401 with type `urn:stube:problem:unauthenticated` or HTTP 403 with type `urn:stube:problem:forbidden`
- **THEN** the app discards the session and displays no household content

#### Scenario: Load more tracks

- **WHEN** the Music list has a next page
- **THEN** loading more keeps the existing cursor, title order and track playback behaviour
