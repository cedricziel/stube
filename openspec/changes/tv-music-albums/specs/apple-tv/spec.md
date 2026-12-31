## ADDED Requirements

### Requirement: Play a music album

The TV SHALL list the albums the viewer may play by title with their covers, and SHALL play an opened album's tracks in disc and track order.

#### Scenario: Play from the start

- **WHEN** a listener opens an album and selects Play
- **THEN** its first track plays and each following track starts when the one before it ends, until the last track ends

#### Scenario: Start at a track

- **WHEN** a listener selects a track in an album
- **THEN** that track plays and the album continues after it

#### Scenario: Move between tracks

- **WHEN** a listener selects Next or Previous on Now Playing
- **THEN** the neighbouring track plays with its own title and progress, and Previous restarts a track that has played for more than three seconds

#### Scenario: Track that cannot play

- **WHEN** Apple TV cannot play a track of the album
- **THEN** the TV says so and offers the next track

#### Scenario: Album no longer available

- **WHEN** the server refuses the album or one of its tracks
- **THEN** playback stops and the TV asks to sign in again

### Requirement: Browse music artists

The TV SHALL list artists by name and SHALL show an opened artist's own albums before the albums they appear on.

#### Scenario: Open an artist

- **WHEN** a listener opens an artist and selects an album
- **THEN** the album opens and plays as it does from the album list

### Requirement: Keep music playing while browsing

The TV SHALL keep music playing while the listener browses music and photos.

#### Scenario: Look at photos

- **WHEN** a listener leaves Now Playing and opens photos
- **THEN** the music continues, Play/Pause controls it outside a photo, and Music offers a way back to Now Playing

#### Scenario: Stop the music

- **WHEN** the app goes to the background, or the viewer signs out or loses access
- **THEN** the music stops

#### Scenario: Watch a video

- **WHEN** a video starts
- **THEN** the music pauses and the listener can continue it from Now Playing
