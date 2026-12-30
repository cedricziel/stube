# Spec Delta

## Purpose

Builds each household's music library from the audio files in Files, without copying audio, and lets members and agents browse the tracks, albums, artists and genres they are allowed to see.

## ADDED Requirements

### Requirement: Library is built from Files events

The `music` module SHALL derive its library from `dev.stube.files.file.*` events and their `.snapshot` records through an event subscriber that declares `backfill: true`, filtered to the audio MIME allowlist and to folder-image file names. Music SHALL NOT store a copy of any audio file.

#### Scenario: Existing files indexed after enabling

- **WHEN** a household has 300 MP3 and FLAC files in Files and enables `music`
- **THEN** the backfill delivers snapshot records for them, and after the index jobs run `GET /api/music/v1/tracks` lists 300 tracks

#### Scenario: New upload indexed

- **WHEN** a member uploads `Abbey Road/01 Come Together.flac` to Files
- **THEN** a track for that file appears with state `indexed` after its `music.index` job runs, and no new blob is stored for its audio

#### Scenario: Non-audio file ignored

- **WHEN** Files emits `dev.stube.files.file.created` for a PDF
- **THEN** no track row is created and the event is acknowledged

#### Scenario: Redelivered or stale event

- **WHEN** an event for file F arrives with a `subject_version` lower than or equal to the version Music already stored for F
- **THEN** Music changes nothing and enqueues no job

#### Scenario: Module disabled for the household

- **WHEN** `music` is disabled for household H and a member of H calls `GET /api/music/v1/tracks`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Songs in mounted folders are read behind uploads

A file on an external storage mount SHALL get a track, and Music SHALL read its tags in the background, one file at a time in a queue of its own, unless the mount's switch is off (`files` design D29). A disk that is away, busy or switched off SHALL NOT mark a song as failed. Music SHALL NOT read pictures of these songs yet.

#### Scenario: Songs of an attached folder appear

- **WHEN** a mounted folder with 1,000 songs is attached, or was attached before Music could read it
- **THEN** each song appears in the library with its tags after a run has read it, and an uploaded song is indexed meanwhile

#### Scenario: Disk away

- **WHEN** the disk of a mounted folder does not answer while songs in it wait
- **THEN** the songs stay `pending`, songs on other disks are read, and a later run reads the rest once the disk is back

#### Scenario: Changed song

- **WHEN** a song in a mounted folder changes, or an admin asks for a rescan
- **THEN** it stays in the library as it was until Music has read it again

#### Scenario: Progress for admins

- **WHEN** somebody who manages the household, and then a member who does not, calls `GET /api/music/v1/library`
- **THEN** the first gets `mounted` with `total` and `waiting`, and the member gets `mounted: null`

### Requirement: File changes keep the library current

A changed file SHALL be re-indexed; a moved or renamed file SHALL keep its track id and update its folder and name; a permanently deleted file SHALL remove its track, its playlist entries and annotations, keep play history rows with their metadata and no track reference, remove its authorization tuples and search document, and refresh its album and artists. Albums and artists without remaining tracks SHALL be deleted.

#### Scenario: Retagged file

- **WHEN** a member replaces a file's content with a version whose title tag changed
- **THEN** the track keeps its id, shows the new title, its `revision` increases and `dev.stube.music.track.updated` is emitted

#### Scenario: File moved

- **WHEN** a file is moved to another folder
- **THEN** the track keeps its id and reports the new folder path

#### Scenario: Last track of an album deleted

- **WHEN** the only remaining file of album A is deleted
- **THEN** track and album are removed, `dev.stube.music.track.deleted` and `dev.stube.music.album.deleted` are emitted, and A no longer appears in `GET /api/music/v1/albums`

#### Scenario: Played track deleted

- **WHEN** a track that appears in an account's play history is deleted
- **THEN** `GET /api/music/v1/plays` still lists the play with its title and artist and without a track id

### Requirement: Trashed files are hidden and restored files reappear

On `dev.stube.files.file.trashed` the module SHALL hide the track from every REST, MCP, OpenSubsonic, search, stream and artwork path while keeping its row, annotations and playlist entries, and SHALL emit `dev.stube.music.track.trashed`; on `dev.stube.files.file.restored` it SHALL show the track again and emit `dev.stube.music.track.created`. Albums and artists with only trashed tracks SHALL be hidden.

#### Scenario: Trashed track hidden

- **WHEN** a member moves an indexed FLAC file to the Files trash
- **THEN** `GET /api/music/v1/tracks` no longer lists it, `GET /api/music/v1/tracks/{id}/stream` answers 404 with problem type `urn:stube:problem:not-found`, and global search no longer finds it

#### Scenario: Trashed track hidden over MCP and OpenSubsonic

- **WHEN** an agent calls `music_get_track` and a Subsonic client calls `getSong` for a trashed track
- **THEN** the tool returns a `urn:stube:problem:not-found` error and the client receives error code 70

#### Scenario: Restored track reappears

- **WHEN** the member restores the file from the trash
- **THEN** the track is listed and found by search again with the same id, its stars and playlist entries are back, and `dev.stube.music.track.created` is emitted

#### Scenario: Album of a trashed folder

- **WHEN** a member trashes a folder that holds a whole album
- **THEN** the album disappears from `GET /api/music/v1/albums` and reappears with the same id after the folder is restored

#### Scenario: Another member cannot see a trashed track either

- **WHEN** member B, who can view the trashed file's folder, requests the track
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: File renames update the track without re-reading content

On `dev.stube.files.file.updated` whose `changed` contains `name` but not `content`, the module SHALL update the track's file name and path, keep its id, refresh its search document and folder-based album grouping, and SHALL NOT re-read the audio content.

#### Scenario: Untagged file renamed

- **WHEN** a member renames the untagged file `Demo 3.wav` to `Final take.wav`
- **THEN** the track keeps its id, its title becomes `Final take`, and global search finds it under the new title

#### Scenario: Renamed file of another member's private folder

- **WHEN** member A renames a file in a folder only A can view and member B searches for the new name
- **THEN** B's results contain no music object for it

### Requirement: Folder renames and moves update paths

On `dev.stube.files.folder.moved` and on `dev.stube.files.folder.updated` whose `changed` contains `name` or `path`, the module SHALL rewrite the stored folder path prefix from `old_path` to `path` within the folder's space and refresh affected albums, without re-reading audio content.

#### Scenario: Folder renamed

- **WHEN** a member renames the folder `Music/Beatls` to `Music/Beatles`
- **THEN** every track below it reports a folder path starting with `Music/Beatles` and keeps its id

#### Scenario: Folder event without the old path

- **WHEN** the event log holds a folder rename from before Files sent `old_path`, followed by the upload of an audio file and a rename that has it
- **THEN** the audio file becomes a track and the second rename is applied

#### Scenario: Repeated place of a file

- **WHEN** a track has a former folder path and Files publishes `file.moved` with the current path, an empty `changed` and the version the track already has
- **THEN** every track and folder image of that folder has the current path, no audio file or picture is read again, and a second event with the same path changes nothing

#### Scenario: Repeated place ahead of a content change

- **WHEN** `file.moved` with an empty `changed` carries a newer version than the track has, and `file.updated` with that version and `changed: ["content"]` follows
- **THEN** the track's tags are read again

#### Scenario: Folder names swapped

- **WHEN** the folders of two albums that are grouped by folder swapped their names and Files repeats the places
- **THEN** each album gets the cover of the tracks it now has

#### Scenario: Folder of an album without an album artist renamed

- **WHEN** the folder of an album that is grouped by folder gets another name
- **THEN** the album keeps its id and its artwork, also when a track trashed after the rename had formed an album of its own

#### Scenario: Trashed track deleted for good

- **WHEN** a trashed audio file is deleted permanently and Files publishes `deleted` with the version it was trashed with
- **THEN** the track, its playlist entries and its annotations are removed and `dev.stube.music.track.deleted` is emitted

### Requirement: Music catches up after it was off

After Music was off for a household, it SHALL take over the deletions and the trash state of the files it missed. It SHALL delete a track only when Files answers that the file is gone.

#### Scenario: Files changed while Music was off

- **WHEN** a household turns Music off, deletes one audio file for good, moves another to the trash and restores a third from it, and turns Music on again
- **THEN** the first track is deleted as after `file.deleted`, the second is hidden for the owner and for a member the folder is shared with, in the library and in search, and the third is back for both; a later restore of the second brings it back with its playlist entries and annotations

#### Scenario: Files cannot answer

- **WHEN** Files fails, does not know, or the file is on a mount that is offline
- **THEN** the track keeps its playlist entries and annotations, and Music asks again later

### Requirement: Tags are read from the common formats

The index job SHALL read ID3v2.3 and ID3v2.4 tags, Vorbis comments (FLAC, Ogg Vorbis, Opus), MP4 metadata atoms and FLAC metadata blocks, with APE and ID3v1 as fallbacks, and SHALL map them to the track fields of the design's field table, including MusicBrainz ids, multi-value artists, compilation flags, ReplayGain and embedded lyrics.

#### Scenario: ID3v2.4 multi-value artists

- **WHEN** an MP3 has `TPE1` with the values `Daft Punk` and `Pharrell Williams` separated by NUL
- **THEN** the track lists two artists in that order and each is a separate artist

#### Scenario: Vorbis comment repeated fields

- **WHEN** a FLAC file has two `ARTIST` fields and two `GENRE` fields
- **THEN** the track has two artists and two genres

#### Scenario: MP4 metadata

- **WHEN** an M4A file has `©nam`, `©ART`, `aART`, `trkn` 3/12 and `disk` 1/2
- **THEN** the track has that title, artist and album artist, track 3 of 12, disc 1 of 2

#### Scenario: MusicBrainz ids

- **WHEN** a FLAC file carries `MUSICBRAINZ_TRACKID`, `MUSICBRAINZ_ALBUMID` and `MUSICBRAINZ_ARTISTID`
- **THEN** the track exposes the recording id as `mbid`, the album exposes the release id, and the artist exposes the artist id

### Requirement: Files without usable tags stay playable

A file without tags SHALL be indexed with its file name as title, its folder name as album title and the synthetic `Unknown Artist`; a file whose tags cannot be parsed SHALL be indexed the same way with state `failed` and error code `tags-unreadable` and SHALL remain streamable.

#### Scenario: No tags

- **WHEN** a WAV file without tags named `Demo 3.wav` in folder `Rehearsals` is indexed
- **THEN** the track's title is `Demo 3`, its artist is the synthetic `Unknown Artist`, its album title is `Rehearsals`, and `tag_status` is `none`

#### Scenario: Unreadable tags

- **WHEN** an MP3 has a corrupt ID3v2 header that the parser rejects
- **THEN** the track is listed with file-name fallbacks, `state` `failed` and `error_code` `tags-unreadable`, and it is still streamable

#### Scenario: Parsed tags are retained for album assembly

- **WHEN** a track is indexed from tags containing album and artist metadata
- **THEN** the normalized metadata needed for deterministic album and artist assembly is retained with the track without storing source audio or embedded picture bytes

### Requirement: Audio properties are read with partial reads

The index job SHALL record duration, codec, bitrate, sample rate, bit depth and channel count of every track, and SHALL read only the byte ranges of the source it needs for tags and properties.

#### Scenario: Large file read partially

- **WHEN** a 1.2 GB FLAC file is indexed
- **THEN** the job reads its metadata through range reads that total less than 5 MiB

### Requirement: Albums are grouped deterministically

Tracks SHALL be grouped into albums by MusicBrainz release id when present, else by album artists and album title when an album artist is tagged or the track is a compilation, else by folder and album title.

#### Scenario: Same title, different albums

- **WHEN** two folders each hold an album titled `Greatest Hits`, one by Queen and one by ABBA, both with album artist tags
- **THEN** the library lists two albums

#### Scenario: Multi-disc album across folders

- **WHEN** `CD1/` and `CD2/` hold tracks with the same album title and album artist
- **THEN** the library lists one album with two discs

### Requirement: Tracks from an upload link join an album

A track that came through an upload link SHALL join the album its tags name and count in its number of tracks and duration. While the album has a live track through no link, it SHALL change nothing else the album or its artists show, such as titles, dates, genres, artists and disc names. An album with tracks from several links only SHALL show what the tracks of the oldest link say. A track with an unknown writer SHALL count as one through no link.

#### Scenario: Guest's track with the tags of a household album

- **WHEN** a guest who may only upload sends a track to another folder whose tags name an album of the household, with another spelling, year, genre and disc name
- **THEN** the album lists one track more, and its title, year, artists and disc names stay as they were

#### Scenario: Guest's track with the album's release id

- **WHEN** a guest's track carries the MusicBrainz release id of a household album, another title and a compilation flag
- **THEN** the album keeps its title and album artist and is no compilation

#### Scenario: Guest credits a household artist

- **WHEN** a guest sends another album whose album artist is an artist of the household in other capitals and with a MusicBrainz artist id
- **THEN** the album appears under that artist, and the artist keeps its name and has no identifier

#### Scenario: Guest had the album first

- **WHEN** a guest sent an album and the household then adds a track of it
- **THEN** the album shows what the household's track says

#### Scenario: Genre of a guest's track

- **WHEN** a guest's `Pop` track is in a household album that shows `Rock`
- **THEN** the genre list counts the track under `Pop` and the album only under `Rock`

#### Scenario: Refresh without a change

- **WHEN** a guest's track credits a household artist with a MusicBrainz artist id and the library is refreshed twice
- **THEN** the second refresh changes no revision and publishes no event

#### Scenario: Guest reads no album

- **WHEN** a guest with an upload link requests the album that the track joined
- **THEN** the request is refused

### Requirement: Compilations

An album SHALL be a compilation when a track carries a compilation flag, its MusicBrainz release type contains `compilation`, its album artist is in `various_artists_names`, or it is grouped by folder and its tracks have different artists and no album artist. Compilations SHALL have the synthetic artist `Various Artists` as album artist and SHALL appear under each track artist.

#### Scenario: Untagged compilation in one folder

- **WHEN** a folder holds tracks with album title `Summer Mix` and five different artists and no album artist tag
- **THEN** the library lists one album `Summer Mix` with album artist `Various Artists` and `compilation` true, and each track artist lists it under "appears on"

### Requirement: Artist identity and credits

Artists SHALL be identified by MusicBrainz artist id when known, else by normalised name. Several artists SHALL be credited only from explicit multi-value tags; free-text credits SHALL NOT be split unless the instance configures `artist_separators`.

#### Scenario: Featured artist credit not split

- **WHEN** a track has the single artist value `Santana feat. Rob Thomas` and the instance sets no separators
- **THEN** one artist named `Santana feat. Rob Thomas` is credited

#### Scenario: MusicBrainz id joins spelling variants

- **WHEN** one track credits `Beyonce` and another `Beyoncé`, both with the same MusicBrainz artist id
- **THEN** both tracks are credited to one artist

### Requirement: Artwork selection

An album's artwork SHALL be the front-cover picture of its lowest-numbered track that has one, else another embedded picture, else a folder image in the album folder named `cover`, `folder`, `front`, `album` or `albumart` (JPEG, PNG or WebP), in that order. An artist's artwork SHALL be an `artist.*` image in the parent folder of its albums, else its most recent album's artwork.

#### Scenario: Embedded cover

- **WHEN** an album's first track embeds a 1400×1400 JPEG front cover
- **THEN** the album's artwork offers sizes 128, 300, 600 and 1200, and the original is stored once even if all tracks embed it

#### Scenario: Folder image fallback

- **WHEN** no track of an album embeds a picture and its folder holds `Folder.PNG`
- **THEN** the album's artwork is derived from `Folder.PNG`

### Requirement: Artwork in library reads

Albums, artists and the album a track names SHALL carry `artwork`, the global ID of a picture or null, with the same value over REST and MCP. They SHALL name only a picture that the caller may see under "Artwork visibility". An artist without such an `artist.*` image SHALL carry the artwork of the most recent of the artist's albums that names one, else null.

#### Scenario: Folder cover out of reach

- **WHEN** an album's cover is an image in A's private folder and member B can view only another copy of the album without an image
- **THEN** the album has `artwork` null for B, the artist shows B the cover of an older album, and A sees the image on both

#### Scenario: Newest album is private

- **WHEN** an artist's newest album lies in A's private folder and member B can view two older albums with covers
- **THEN** B sees the cover of the newer of those two on the artist, and A the cover of the newest album

#### Scenario: Album without a picture

- **WHEN** a member lists albums and one has no picture
- **THEN** its `artwork` is null

### Requirement: Album cover for each person

An album with an embedded picture SHALL show that one to everybody who sees the album. Any other SHALL show a folder image beside a track of the album that the caller can view: the one chosen for the household when it is among them, else the best by name.

#### Scenario: Each copy has its cover

- **WHEN** A and B keep copies of one album in private folders, each with a `cover.jpg`, the same one or another
- **THEN** each of them gets the cover beside their own copy, and a request for a picture that lies only in the other's folder gets 404

#### Scenario: Cover follows its folder

- **WHEN** B renames the folder of their copy, or replaces the image in it
- **THEN** B sees the cover in the new place, or the new picture once the artwork job has run, and nothing serves the old one

### Requirement: Pictures from an upload link

A picture that came through an upload link SHALL count only for an album or artist whose tracks came through that link. One that also has tracks through no link SHALL take pictures only from those tracks and from images through no link; one with tracks from several links only SHALL take them from the oldest link. A file with an unknown writer SHALL count as one through no link. A move, rename, copy, trash, restore or repeated snapshot SHALL keep the link; new content SHALL set it.

#### Scenario: Cover from an upload link beside the household's tracks

- **WHEN** an album's folder holds the household's tracks and `folder.png`, and a guest who may only upload sends `cover.png` there through an upload link
- **THEN** the album keeps the artwork from `folder.png`, and `cover.png` stays in Files

#### Scenario: Tracks and cover through the same link

- **WHEN** a guest sends the tracks of an album and `cover.png` through one upload link
- **THEN** the album's artwork is derived from `cover.png`

#### Scenario: Cover through another link

- **WHEN** the tracks of an album came through one upload link and `cover.png` through another
- **THEN** the album has no artwork

#### Scenario: Newer album from a guest

- **WHEN** the household has an album by an artist, and a guest sends a newer album by that artist with an `artist.jpg` in its parent folder
- **THEN** the guest's album shows its own artwork, and the artist keeps the artwork of the household's album

#### Scenario: Cover from an upload link gets new content

- **WHEN** someone who may edit the folder replaces the content of a cover that came through an upload link
- **THEN** the cover counts for the household's album, and restoring the guest's version takes it away again

#### Scenario: Files from before the update

- **WHEN** an album's tracks and cover were stored before Files recorded who wrote them
- **THEN** the album keeps the artwork it shows

### Requirement: Albums while a track waits to be read again

A track with new content from the origin that wrote the old one SHALL keep its place in its album until Music has read it again. While a track that decides the album waits, the album and its artists SHALL keep their artwork. A track in the trash SHALL count again for its album once it is restored.

#### Scenario: Household track gets new content

- **WHEN** a household album also has a guest's track and cover, someone in the household replaces the household's track, and Music has not read it yet
- **THEN** the album keeps its artwork, its details and its number of tracks

#### Scenario: Household track comes back from the trash

- **WHEN** the only household track of an album that also has a guest's track goes to the trash and is restored, alone or with its folder
- **THEN** the album shows the household's artwork and details again

### Requirement: Artwork storage and limits

Embedded originals SHALL be stored once per content hash, and the sizes 128, 300, 600 and 1200 pixels SHALL be derived as blobs owned by Music; folder images SHALL be read in place. An image that fails to decode or declares more than 64 megapixels SHALL be skipped in favour of the next candidate.

#### Scenario: Decompression bomb

- **WHEN** an embedded picture declares 50000×50000 pixels
- **THEN** it is skipped with `error_code` `artwork-unreadable` and the next candidate is used

### Requirement: Track visibility follows the source file

A track SHALL be visible to a principal exactly when the principal can `view` its source file; an album or artist SHALL be visible when at least one of its tracks is. Every read and write path SHALL check authorization before returning or changing data, answering 404 `urn:stube:problem:not-found` for objects the caller cannot view.

#### Scenario: Private folder

- **WHEN** member A keeps audio files in a folder only A can view and member B lists tracks
- **THEN** B's list contains none of those tracks and none of their albums or artists

#### Scenario: Direct access to an invisible track

- **WHEN** member B calls `GET /api/music/v1/tracks/{id}` for a track in A's private folder
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: File shared later

- **WHEN** A shares the folder with B
- **THEN** B's next track list includes those tracks without re-indexing

#### Scenario: Other household

- **WHEN** a member of household H2 requests a track id from household H1
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Token without household

- **WHEN** an instance-admin token without a household calls `GET /api/music/v1/albums`
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

### Requirement: Browse endpoints over REST and MCP

The module SHALL serve tracks, albums, artists, genres and lyrics under `/api/music/v1` with the design's filters, sorts and sealed cursors, each item carrying the caller's own star, rating and play count, and SHALL expose the same reads as MCP tools (`music_list_*`, `music_get_*`, `music_get_lyrics`) and resources through the same service functions and checks. These endpoints SHALL require scope `music:read`.

#### Scenario: REST and MCP return the same album

- **WHEN** a member calls `GET /api/music/v1/albums/{id}` and an agent of the same member calls `music_get_album` with that id
- **THEN** both return the same album, tracks and artwork ids

#### Scenario: REST and MCP deny the same track

- **WHEN** member B requests a track in A's private folder over REST and over MCP
- **THEN** REST answers 404 `urn:stube:problem:not-found` and the MCP tool returns an error result with the same problem type

#### Scenario: Reopen a selection after source access changes

- **WHEN** a member lists artists, albums and tracks and opens each global ID over REST and MCP
- **THEN** the corresponding lists and details agree for that member
- **WHEN** the member loses access to the only source file
- **THEN** both lists for each kind are empty and both detail reads return `urn:stube:problem:not-found` (HTTP 404) without the old metadata

#### Scenario: Missing scope

- **WHEN** a token with only `files:read` calls `GET /api/music/v1/tracks`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Album list sorted by year

- **WHEN** a member calls `GET /api/music/v1/albums?sort=year`
- **THEN** visible albums are returned oldest first, ties ordered by title, with a cursor when more remain

#### Scenario: Filter by Files object

- **WHEN** a client calls `GET /api/music/v1/tracks?file=stube:files:file:<uuid>` for an indexed audio file the caller can view
- **THEN** the response lists exactly the track built from that file

#### Scenario: Find a track by title

- **WHEN** a member supplies `q` to `GET /api/music/v1/tracks` or `music_list_tracks`
- **THEN** both page only visible tracks whose normalized title contains the normalized query as literal text, with cursors bound to the query
- **AND** hidden or revoked matches contribute neither items nor a continuation

#### Scenario: Invalid sort

- **WHEN** a client calls `GET /api/music/v1/tracks?sort=loudness`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to `sort`

### Requirement: Library status and rescan

`GET /api/music/v1/library` and `music_library_status` SHALL report counts of the caller's visible tracks, albums and artists and the household's pending and failed index counts with error codes. `last_indexed_at` SHALL be the latest successful indexing time among the caller's visible tracks, serialized as an RFC 3339 date-time; metadata and path updates SHALL NOT advance it.

#### Scenario: Status during backfill

- **WHEN** 200 of 300 files are indexed and a member calls `GET /api/music/v1/library`
- **THEN** the response reports 100 pending

### Requirement: Library rescan

`POST /api/music/v1/library/rescan` and `music_rescan_library` SHALL require household `manage`, re-read the tags of every track in the background and answer `202` with the job reference; a retry with the same `Idempotency-Key` SHALL return the same job only while the caller still has household `manage`.

#### Scenario: Rescan by a household admin

- **WHEN** a household admin calls `POST /api/music/v1/library/rescan`
- **THEN** the response is 202 and every track's tags are re-read

#### Scenario: Rescan denied to a member

- **WHEN** a member without household `manage` calls `POST /api/music/v1/library/rescan`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Rescan retried

- **WHEN** `POST /api/music/v1/library/rescan` is retried with the same `Idempotency-Key`
- **THEN** the stored response is replayed and only one rescan job exists

#### Scenario: Rescan over REST and MCP

- **WHEN** a household admin's agent calls `music_rescan_library`
- **THEN** the result carries the same job reference shape as the REST response and the same job deduplication applies

### Requirement: Rescan replay reauthorization

The REST replay SHALL recheck live authorization before disclosing its stored response; a caller who has lost `manage` SHALL receive the RFC 9457 `forbidden` problem without the stored job reference or replay marker.

#### Scenario: Rescan retry after manage access is revoked

- **WHEN** the same authenticated principal retries after losing household `manage`
- **THEN** the route returns RFC 9457 `forbidden` (403), does not disclose the stored job reference or `Idempotency-Replayed` marker, and only one rescan job exists

### Requirement: Library objects are searchable and resolvable

The module SHALL contribute search sources for `music/track`, `music/album`, `music/artist` and `music/playlist` with permission `view`, submit documents in the transactions that change them and remove them when objects are deleted, and SHALL contribute object resolvers for the four types.

#### Scenario: Global search finds an album

- **WHEN** a member searches `GET /api/v1/search?q=abbey` and can view the album `Abbey Road`
- **THEN** the results include the album with its resolved title and deep link `/music/album/{id}`

#### Scenario: Parent search documents hold no hidden child titles

- **WHEN** member B can view one track of an album whose other track `Secret Song` is in A's private folder, and B searches for `Secret Song`
- **THEN** the results contain neither the album nor any snippet with `Secret Song`

#### Scenario: Album counts are per caller

- **WHEN** member B can view 3 of an album's 10 tracks and calls `GET /api/music/v1/albums/{id}`
- **THEN** the response reports 3 tracks and their total duration

#### Scenario: Search hides invisible tracks

- **WHEN** member B searches for a title that exists only in A's private folder
- **THEN** the results contain no music objects for it

#### Scenario: Resolution through the core

- **WHEN** a client resolves a track's global id with `POST /api/v1/objects/resolve`
- **THEN** the summary has the track title, subtitle "artist · album", icon `music-track` and the track's MIME type

### Requirement: Library events

The module SHALL emit `dev.stube.music.track|album|artist|playlist.created|updated|deleted` and `dev.stube.music.track.trashed` CloudEvents in the changing transaction, client-visible with read permission `view`, carrying ids and counts but no titles, with `subject_version` equal to the object's revision.

#### Scenario: Client notified of a new album

- **WHEN** a new album becomes indexed and a member who can view it has the event stream open
- **THEN** the member receives `dev.stube.music.album.created` with the album's global id as subject

#### Scenario: Playlist event carries no entry count

- **WHEN** a playlist shared with B gains an entry whose track B cannot view
- **THEN** B receives `dev.stube.music.playlist.updated` whose data holds only the owner, with no entry count

#### Scenario: Event withheld from a member who cannot view

- **WHEN** a track is created in A's private folder while B has the event stream open
- **THEN** B receives no event for it
