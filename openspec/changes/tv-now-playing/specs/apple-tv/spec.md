## ADDED Requirements

### Requirement: Control music from Now Playing

The TV SHALL show the selected track's authorized artwork or placeholder, credits, playback progress and transport controls while playing audio.

#### Scenario: Control a track

- **WHEN** a listener opens a track and uses the remote
- **THEN** playback starts, Play/Pause toggles audio, and the listener can skip ten seconds in either direction within the known duration and replay after completion

#### Scenario: Wait for duration

- **WHEN** the track duration is missing, indefinite or invalid
- **THEN** no invalid time or fraction appears and seeking remains unavailable

#### Scenario: Leave playback

- **WHEN** the listener goes Back, backgrounds the app, signs out or loses authorization
- **THEN** the player stops and its progress observation ends. A denied read clears the session.

#### Scenario: Hear progress with VoiceOver

- **WHEN** a listener focuses playback progress
- **THEN** VoiceOver receives elapsed time in localized hours, minutes and seconds, with a total only when the duration is known
