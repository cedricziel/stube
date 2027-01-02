# Spec Delta

## Purpose

Defines what people see and do in the Music app of the web desktop: browsing the library, managing the queue and playlists, and a mini-player that keeps playing while they use other apps.

## ADDED Requirements

### Requirement: Module bundle and surfaces

The module SHALL ship a web bundle that implements the client-architecture module contract (`mount(el, ctx) -> { unmount() }`), uses only `ModuleContext` and the module's REST API, imports neither the shell nor another module, and reads every visual value from design tokens. It SHALL declare a `ClientSurface` with nav entry "Music", routes for the library views, album, artist, playlist, track, queue and `/music/play/file/{id}`, and an `open_with` handler for `audio/*`.

#### Scenario: Open from the dock

- **WHEN** a member opens Music from the dock
- **THEN** a Music window shows the albums view of the member's visible library

#### Scenario: Open file metadata before playback is available

- **WHEN** a member uses Open with Music on a file
- **THEN** the library resolves the Files global ID through the authorized tracks filter and opens the visible track with all artist credits in order, or shows an unavailable state when there is no visible match
- **AND** the metadata view requests no audio

#### Scenario: Open an audio file from Files with playback enabled

- **WHEN** a member chooses "Open with Music" on an indexed FLAC file in a Files window
- **THEN** the track starts playing in the mini-player and a Music window shows the track

#### Scenario: Module disabled

- **WHEN** Music is disabled for the household
- **THEN** the dock shows no Music entry and the mini-player is not registered

#### Scenario: Session expired

- **WHEN** the browser session expires and the window's next request gets 401 `urn:stube:problem:unauthenticated`
- **THEN** the window hands control to the shell's sign-in flow and shows no library data

### Requirement: Library views

The Music window SHALL offer albums (artwork grid), artists (grouped by initial), tracks (virtualised, sortable table), genres, playlists, favourites and history views, album, artist and playlist detail pages, and a filter box, all showing only what the module's API returns for the signed-in member, with empty, loading, error and populated states. Errors SHALL be shown from the problem `title` and `detail`, keyed by problem `type`.

#### Scenario: Browse in Hub and reopen a track

- **WHEN** a member opens Music on the desktop or inside Hub
- **THEN** the same bundle lets them browse visible artists, albums and tracks, filter tracks by title and open metadata without starting playback or leaving the client
- **WHEN** they open the same server's `/app/music/track/{global-id}` address in Hub
- **THEN** the bundle requests the detail again under the active account and household and clears prior metadata on denial (404 `urn:stube:problem:not-found` or 403 `urn:stube:problem:forbidden`)
- **AND** a different origin cannot select a track in this session

#### Scenario: Browse with large text

- **WHEN** a member browses on a 320 px phone or in a desktop window with text at twice the usual size
- **THEN** album names show whole, no page scrolls sideways, a track's row gives the room of its small picture to the words, and the title filter takes a line of its own

#### Scenario: Large library

- **WHEN** a member opens the tracks view of a 50000-track library
- **THEN** the first screen renders without loading all tracks and scrolling pages in further tracks through the API cursor

#### Scenario: Albums while scrolling

- **WHEN** a member with 3000 albums opens the albums view and scrolls
- **THEN** each album shows its cover or a placeholder in a square that keeps its size, covers and pages load only as they come near, and a page that fails leaves the albums on screen with an action to load more

#### Scenario: Coming back to the window

- **WHEN** a member returns to a Music window
- **THEN** the list and the scroll position stay until the server answers, and the content goes when the server refuses it

#### Scenario: Back to a list

- **WHEN** a member scrolls far down the albums, artists or tracks, opens one and returns to that list
- **THEN** the list stands where they left it, what they opened has the focus again unless something else took it, the server is asked again, and the content goes when the server refuses it

#### Scenario: Album detail

- **WHEN** a member opens an album
- **THEN** the page shows artwork, album artists, year, discs with disc subtitles, tracks with durations, and actions play, shuffle, play next, add to queue, add to playlist and star

#### Scenario: Another member's private music

- **WHEN** member B opens the deep link `/music/album/{id}` of an album only in A's private folder
- **THEN** the window shows the not-found state and no album data

#### Scenario: Empty library

- **WHEN** a household has no audio files
- **THEN** the albums view explains that music appears when audio files are added to Files

#### Scenario: Live update

- **WHEN** a new album is indexed, or an album gets its cover, while the albums view is open and visible
- **THEN** the view shows it within about a minute without a manual reload and keeps the member's place, and it asks nothing while the page is hidden or the window minimized

### Requirement: Persistent mini-player as a background surface

The module SHALL register a background surface `player` that the shell keeps for the whole session, independent of Music windows. It SHALL own the only audio element and the queue, render the mini-player in the shell's mini-player host, and stop only on pause, sign-out, household switch or module disable. On phone-width layouts it SHALL dock above the shell's bottom navigation in every app.

#### Scenario: Keep playing across windows

- **WHEN** a member starts an album, closes every Music window and works in Files and Photos windows
- **THEN** playback continues without interruption and the mini-player stays visible

#### Scenario: Household switch

- **WHEN** the member switches to another household in the shell
- **THEN** playback stops and the mini-player shows nothing from the previous household

#### Scenario: Phone layout

- **WHEN** the shell is in its one-app-at-a-time phone layout and the member switches from Music to Files
- **THEN** the mini-player stays docked above the bottom navigation and playback continues

#### Scenario: Second browser tab

- **WHEN** the member starts playback in a second tab of the same account
- **THEN** playback in the first tab pauses

### Requirement: Mini-player controls

The mini-player SHALL show artwork, title and artist and offer play/pause, previous, next, seek with elapsed and remaining time, volume, shuffle, repeat, a queue popover and an action that opens or focuses a Music window at the current track's album, and SHALL integrate with the Media Session API for operating-system media controls.

#### Scenario: Open in Music

- **WHEN** no Music window is open and the member activates the mini-player's title
- **THEN** a Music window opens at the album of the current track, with the track marked and in view, or at the track when it has no album

#### Scenario: Media keys

- **WHEN** the member presses the keyboard's next-track media key
- **THEN** the next track in the queue plays

### Requirement: Albums, artists and songs are found as in Photos

A wide Music window SHALL have a sidebar with Albums, Artists and Tracks and a bar with the name of the page. A narrow one SHALL have the switch of web Photos in that bar instead. The bar SHALL offer the search for tracks from every page; with text so large that few words fit on a line, the bar SHALL scroll with the page. The window SHALL be named after the open album, artist or track.

#### Scenario: Search from any page

- **WHEN** a member chooses the search in the bar while looking at artists
- **THEN** the tracks show with the cursor in the search field
- **WHEN** they close the search or press Escape
- **THEN** the field goes, all tracks show again and the search button has the focus

#### Scenario: A narrow page

- **WHEN** a member opens Music at 320 px
- **THEN** the switch and the search stand on one line, and a screen reader still hears the name of the page

#### Scenario: An open album

- **WHEN** a member opens an album
- **THEN** the window and its place among the open apps are named "Music" and the album's title

### Requirement: An album shows what it is and leads back

The page of an album SHALL show its square cover, never cropped further, to the left of its title, its artist, the year, the number of songs and their total length, with "Play album" as the main action. An album without an artist on all its songs SHALL say so. An opened album, artist or track SHALL have a way back in the bar. The player SHALL keep title and artists on one line each, and its play button SHALL be its largest.

#### Scenario: A phone

- **WHEN** a member plays an album at 320 px
- **THEN** the cover is smaller and still beside the words, at least three songs with titles of one or two lines show above the player, and a song names its artists only if they differ from the album's

#### Scenario: Back to where they came from

- **WHEN** a member opens an album from an artist's page and chooses the way back twice
- **THEN** they see the artist, and then the artists

#### Scenario: Opened by its address

- **WHEN** a member opens an album by its address and chooses the way back
- **THEN** they see the albums

### Requirement: Songs are listed as files are

The rows of songs and artists SHALL be as low as those of the web file list, with at least 44 px by touch. A song's row SHALL show its title, its artists and, when known, its length at the end; in an album also its number. A wide window SHALL show the artists in a column of their own, a narrow one below the title. Pictures of artists SHALL be round. The chosen view SHALL be marked as in the albums of web Photos, not as a main action.

#### Scenario: An album's songs

- **WHEN** a member opens an album in a wide window
- **THEN** each song is one line with number, title, artists and length, and the titles start at the same place

#### Scenario: A song without a length

- **WHEN** the length of a song is not known
- **THEN** its row ends without one

### Requirement: The browser's own controls know the song

While the player in the Music window holds a track, it SHALL tell the browser its title, artists, album and cover, whether it plays and where it is, and follow the browser's play, pause, previous, next and seek actions. Next SHALL be offered only while another track follows. The browser SHALL be told nothing once the window closes, the session ends or the member may no longer hear the track.

#### Scenario: Keys of a headset

- **WHEN** music plays behind another window and the member presses pause and then next on a headset
- **THEN** the track pauses, and then the next one plays and is named

#### Scenario: The Music window closes

- **WHEN** the member closes the Music window
- **THEN** the music stops, and the lock screen names no track and offers no buttons

### Requirement: Player in the Music window

Until the background surface exists, the Music window SHALL open as wide as the other apps' windows and show a player of its own, built from tokens rather than the browser's media controls: one play or pause control, previous and next, a position that pointer and keyboard can set, elapsed time and length, and, where the window is at least 640 px wide, volume with a button that mutes and unmutes. Every control SHALL have an accessible name, and the position SHALL be spoken as a time.

#### Scenario: Position by keyboard

- **WHEN** the position has focus and the member presses the right arrow key, then Space
- **THEN** the track moves five seconds on and pauses or plays

#### Scenario: A wide window

- **WHEN** the window is at least 40rem wide
- **THEN** the player is one band: the cover with title and artist, then the buttons over the position, then volume

#### Scenario: A phone

- **WHEN** the window is narrower than 640 px
- **THEN** the player offers no volume of its own

#### Scenario: Large text

- **WHEN** only a few words fit on a line, for example with text at twice the usual size on a phone
- **THEN** the player shows its buttons and position first, takes at most 60% of the window, and the title and artists are a scroll away inside it

#### Scenario: Still loading

- **WHEN** the player waits for a track's sound
- **THEN** it says that the track is loading until sound is there

#### Scenario: A track that failed

- **WHEN** a track does not load or breaks while it plays, and the member uses the player's or the row's play button
- **THEN** the player showed it as stopped, and loads it again

#### Scenario: Mute

- **WHEN** the member uses the speaker button, and uses it again
- **THEN** the sound stops and returns, the button names what it does next, and the volume keeps its level

#### Scenario: One disc

- **WHEN** an album has a single disc
- **THEN** the album page shows no disc heading

### Requirement: The song outside the Music window

Until the background surface exists, the Music window SHALL tell its host what it plays, so that the host can show it beside other apps, pause it and go on to the next track. Closing the window ends the music. When the host asks for the song, the window SHALL stay as it is if it shows the song or its album, and otherwise open the track's page.

#### Scenario: Another app in front

- **WHEN** a song plays and the member opens Files
- **THEN** title, cover and a pause button stay in sight: in the dock on the desktop, above the bottom bar on a phone

#### Scenario: Back to the album

- **WHEN** the window shows the song's album, scrolled down, and the member chooses the song outside it
- **THEN** the window comes to the front where the member left it

### Requirement: The row of the track the player holds

The row of the track the player holds SHALL be marked by more than colour, and its button SHALL pause and resume it.

#### Scenario: The track that plays

- **WHEN** a track plays and the member looks at its row
- **THEN** the row is marked and its button pauses the track, then resumes it

### Requirement: Format selection and playback errors

The player SHALL request the original when the browser reports it can play the track's MIME type and the account's `max_bitrate_kbps` allows it; otherwise the account's `stream_format`, else Opus, AAC or MP3 in that order of browser support. Seeking in a transcoded track SHALL reload with `offset`. On `transcoder-busy` it SHALL retry after `Retry-After`; on `not-found` or `source-unavailable` it SHALL skip to the next track and show a toast.

#### Scenario: Safari and FLAC

- **WHEN** a browser without FLAC support plays a FLAC track and the account setting is `auto`
- **THEN** the player requests the first transcode format the browser supports

#### Scenario: Track became invisible

- **WHEN** the next queued track's file was moved to a folder the member cannot view
- **THEN** the stream request gets 404 `urn:stube:problem:not-found` and the player skips to the following track with a toast

### Requirement: Queue and plays

The player SHALL support play now, play next, add to queue, reorder by drag or keyboard, remove, clear, shuffle with the current track first, and repeat off, all or one. It SHALL save the queue with `PUT /api/music/v1/queue` two seconds after the last change, on pause and on page hide, restore it on load without autoplay, and submit a play after half the track or four minutes, whichever comes first, with a now-playing update at the start.

#### Scenario: Resume after reload

- **WHEN** the member reloads the page mid-track
- **THEN** the mini-player shows the same queue, track and position, paused

#### Scenario: Short skip is not a play

- **WHEN** the member skips a five-minute track after one minute
- **THEN** no play is recorded for it

#### Scenario: Queue from a Subsonic client

- **WHEN** the member saved a play queue on a phone with a Subsonic client and then opens the web desktop
- **THEN** the mini-player restores that queue and position

### Requirement: Drag and drop between windows

Tracks, albums, artists and playlists SHALL be draggable as `application/x-stube-object` global ids; the queue, the mini-player and playlist views SHALL accept them, expanding albums and artists to their tracks in order. Audio files dragged from a Files window SHALL be resolved to their tracks and queued; other objects SHALL be refused with a visible hint.

#### Scenario: Drag an album to the mini-player

- **WHEN** the member drags an album from a Music window onto the mini-player
- **THEN** the album's tracks are added after the current track

#### Scenario: Drag a file from Files

- **WHEN** the member drags an indexed MP3 from a Files window onto the queue
- **THEN** its track is appended to the queue

#### Scenario: Drag a photo

- **WHEN** the member drags a photo onto the queue
- **THEN** nothing is added and the drop target shows that only music can be dropped

### Requirement: Accessible controls

Every control of the Music window and mini-player SHALL have an accessible name and keyboard operation: Space toggles playback when the mini-player has focus, arrow keys move through lists, Enter plays the focused item, Alt+Up and Alt+Down move queue entries, and track changes SHALL be announced through a polite live region.

#### Scenario: Keyboard-only playback

- **WHEN** a member uses only the keyboard to focus an album, press Enter, then focus the mini-player and press Space
- **THEN** the album starts and then pauses

#### Scenario: Screen reader announcement

- **WHEN** the next track starts
- **THEN** the live region announces its title and artist
