# Spec Delta

## Purpose

Delivers track audio and artwork to browsers and music apps: originals with HTTP range requests, and transcodes made on the fly with bounded resources and a temporary cache.

## ADDED Requirements

### Requirement: Originals stream with range requests

`GET` and `HEAD /api/music/v1/tracks/{id}/stream` SHALL serve the original bytes of a track the caller can view, supporting single byte ranges, `If-None-Match`, `If-Range` and a strong `ETag` derived from the content, with `Accept-Ranges: bytes`, the track's MIME type and `Cache-Control: private, no-cache`. A request for several ranges SHALL get the full representation. `HEAD` SHALL ignore `Range` and describe the full representation (RFC 9110 §14.2). Streaming SHALL NOT record a play.

#### Scenario: Full request

- **WHEN** a member requests the stream of a 30 MB FLAC track without a `Range` header
- **THEN** the response is 200 with `Content-Length` 30 MB, `Content-Type: audio/flac` and `Accept-Ranges: bytes`

#### Scenario: Range request

- **WHEN** the request carries `Range: bytes=1000000-`
- **THEN** the response is 206 with `Content-Range: bytes 1000000-<size-1>/<size>` and the bytes from offset 1000000

#### Scenario: Unsatisfiable range

- **WHEN** the request carries `Range: bytes=999999999-` for a smaller file
- **THEN** the response is 416 with problem type `urn:stube:problem:blobs:range-not-satisfiable` and `Content-Range: bytes */<size>`

#### Scenario: Not modified

- **WHEN** the request carries `If-None-Match` equal to the track's current `ETag`
- **THEN** the response is 304 without a body

#### Scenario: Download

- **WHEN** the request adds `download=true`
- **THEN** the response carries `Content-Disposition: attachment` with the file name encoded per RFC 6266

#### Scenario: Track not visible

- **WHEN** a member requests the stream of a track whose source file they cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and no bytes are read

#### Scenario: External mount offline

- **WHEN** the track's source is on an external mount that is currently unavailable
- **THEN** the response is 503 with problem type `urn:stube:problem:music:source-unavailable` and `Retry-After: 30`

#### Scenario: No play recorded

- **WHEN** a client streams a track to the end
- **THEN** the caller's play history is unchanged

### Requirement: On-the-fly transcoding

The stream endpoint SHALL transcode when `format` is `mp3`, `opus` or `aac` and differs from the source codec, or when the source bitrate exceeds `bitrate`, clamping bitrates to the profile's allowed set and starting at `offset` seconds. A live transcode SHALL answer 200 with `Accept-Ranges: none` and ignore `Range`. `GET /api/music/v1/formats` and `music_list_formats` SHALL list the available profiles.

#### Scenario: FLAC to Opus

- **WHEN** a member requests `format=opus&bitrate=128` for a FLAC track
- **THEN** the response is 200 `audio/ogg` carrying Opus audio at 128 kbps

#### Scenario: Bitrate clamped

- **WHEN** a member requests `format=mp3&bitrate=200`
- **THEN** the transcode uses 192 kbps

#### Scenario: Original already suitable

- **WHEN** a member requests `format=mp3&bitrate=320` for a 256 kbps MP3 track
- **THEN** the original bytes are served with range support

#### Scenario: Seek in a transcode

- **WHEN** a member requests `format=aac&offset=95`
- **THEN** the audio starts 95 seconds into the track

#### Scenario: Unknown format

- **WHEN** a member requests `format=wma`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to `format`

#### Scenario: Formats listed the same over REST and MCP

- **WHEN** a member calls `GET /api/music/v1/formats` and an agent of the same member calls `music_list_formats`
- **THEN** both return the same profiles and bitrates

#### Scenario: Formats require a music scope

- **WHEN** a token without `music:read` calls `GET /api/music/v1/formats`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Transcoder process confinement

The module SHALL run `ffmpeg` from a fixed argument template whose only variables are validated numbers and a demuxer pinned from the track's indexed container, with only the `pipe` and `fd` protocols, input only on stdin or one inherited descriptor, a Landlock jail on Linux, an empty environment and a timeout, and SHALL terminate it when the client disconnects.

#### Scenario: Hostile file name

- **WHEN** a track's file name is `-i http:evil.example x.flac` and a member requests a transcode
- **THEN** the ffmpeg argument list contains no part of the file name and ffmpeg opens no network connection

#### Scenario: Playlist-shaped payload

- **WHEN** a member uploads an HLS playlist named `song.mp3` that references `file:/data/other/private.flac` and requests `format=opus` for it
- **THEN** ffmpeg runs with the `mp3` demuxer and without the `file` protocol, opens no path, and the response contains no audio from the referenced file

#### Scenario: Unknown container is not transcoded

- **WHEN** a track's container was not identified at indexing and a member requests `format=mp3`
- **THEN** no ffmpeg process starts and the original is served if playable, else the response is 503 with problem type `urn:stube:problem:music:transcoding-unavailable`

#### Scenario: Client disconnects

- **WHEN** the client closes the connection after 10 seconds of a transcode
- **THEN** the ffmpeg process is terminated and its partial cache file is deleted

### Requirement: Transcodes are cached in scratch

Completed transcodes that start at offset 0 SHALL be cached in the module's scratch directory under the household, keyed by source identity, profile and bitrate, and served like originals with `Content-Length`, ranges and a strong `ETag`. Concurrent requests for the same key SHALL share one ffmpeg process. The cache SHALL be evicted least-recently-used to stay under `transcode_cache_bytes`, SHALL NOT be shared between households, and SHALL be empty after a restart.

#### Scenario: Second play served from cache

- **WHEN** a track was fully transcoded to MP3 192 once and a member requests the same profile again with `Range: bytes=0-1023`
- **THEN** the response is 206 from the cache and no ffmpeg process starts

#### Scenario: Concurrent requests

- **WHEN** two requests for the same uncached transcode arrive at the same time
- **THEN** one ffmpeg process runs and both responses carry the same audio

#### Scenario: Households isolated

- **WHEN** households H1 and H2 hold the same audio file and H1 transcoded it
- **THEN** H2's first request starts its own transcode

#### Scenario: Cache bounded

- **WHEN** a new cache entry would exceed `transcode_cache_bytes`
- **THEN** the least recently used entries are deleted until it fits

### Requirement: Transcoding is bounded and degrades clearly

The module SHALL run at most `max_concurrent_transcodes` ffmpeg processes per instance and `per_account_transcodes` per account; a request beyond either limit SHALL get 503 `urn:stube:problem:music:transcoder-busy` with `Retry-After: 5`. When no usable ffmpeg is configured, `formats` SHALL list only `raw` and a request that needs a transcode SHALL get 503 `urn:stube:problem:music:transcoding-unavailable`.

#### Scenario: Instance limit reached

- **WHEN** the instance limit is 2, two transcodes are running and a third request needs a transcode
- **THEN** the response is 503 with problem type `urn:stube:problem:music:transcoder-busy` and `Retry-After: 5`

#### Scenario: Per-account limit

- **WHEN** one account already runs two transcodes and requests a third
- **THEN** the response is 503 with problem type `urn:stube:problem:music:transcoder-busy`, and another account's request is still served

#### Scenario: ffmpeg missing

- **WHEN** the server starts without an ffmpeg binary and a member requests `format=opus`
- **THEN** the module is running, `GET /api/music/v1/formats` lists only `raw`, and the stream request gets 503 with problem type `urn:stube:problem:music:transcoding-unavailable`

### Requirement: Artwork delivery

`GET /api/music/v1/artwork/{id}?size=` SHALL serve the derived size closest to and not smaller than `size`, else the largest; without `size` it SHALL serve the largest. It SHALL never serve the original, and a derived size SHALL carry no metadata of it, such as a location. Answers SHALL have a strong `ETag` and `Cache-Control: private, no-cache`.

#### Scenario: Thumbnail size

- **WHEN** a member requests `size=250` for an album cover
- **THEN** the 300-pixel JPEG is returned

#### Scenario: No size

- **WHEN** a member requests a cover without `size` whose original is 1400 pixels wide and carries a location
- **THEN** the 1200-pixel JPEG is returned and holds no metadata

### Requirement: Artwork visibility

Artwork SHALL be served only to a caller who can view a track of an album that uses it. A folder image SHALL need a track of that album in the image's folder, and an `artist.*` image a track by that artist in an album folder directly inside the image's folder. Any other request SHALL be answered as for artwork that does not exist.

#### Scenario: Unchanged cover

- **WHEN** a member requests a size with the `ETag` it answered before
- **THEN** the response is 304 while the member can view a track of the album, and 404 afterwards

#### Scenario: Folder cover in a private folder

- **WHEN** A keeps an album with `cover.jpg` in a private folder, and member B can view only another copy of the album in another folder
- **THEN** B's request for that cover gets 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Embedded cover of another copy

- **WHEN** the album's cover is embedded in A's private copy, and member B can view another copy of the album
- **THEN** B gets the cover

#### Scenario: Artist picture in a private folder

- **WHEN** A keeps `artist.jpg` beside private albums of an artist, and member B can view only a song by that artist in another folder
- **THEN** B's request for that picture gets 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Artwork of an invisible album

- **WHEN** member B requests artwork used only by an album in A's private folder
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`
