## ADDED Requirements

### Requirement: Read lyrics on Now Playing

The TV SHALL offer the lyrics stored with the playing track and SHALL NOT offer them for a track without any.

#### Scenario: Timed lyrics

- **WHEN** a listener selects Lyrics on a track with timed lyrics
- **THEN** the current line is highlighted and kept in view as the music plays, also after skipping

#### Scenario: Plain lyrics

- **WHEN** the lyrics have no times
- **THEN** the listener can scroll through the verses with the remote

#### Scenario: Next track

- **WHEN** the next track starts while lyrics are shown
- **THEN** its own lyrics appear, or its cover when it has none

#### Scenario: Lyrics cannot be read

- **WHEN** the lyrics cannot be loaded
- **THEN** the music goes on and Lyrics is not offered
