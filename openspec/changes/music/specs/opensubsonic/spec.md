# Spec Delta

## Purpose

Lets existing Subsonic and OpenSubsonic music apps browse, stream, star, scrobble and manage playlists against a household's Stube library, authenticated with revocable app passwords.

## ADDED Requirements

### Requirement: OpenSubsonic mount and envelope

The module SHALL serve the OpenSubsonic API (version 1, API `1.16.1`) at `/dav/music/rest/{method}` and `{method}.view` over GET and POST, reading parameters from the query string and from a form-encoded POST body. Each response SHALL be a `subsonic-response` with `status`, `version`, `type` `stube`, `serverVersion` and `openSubsonic: true`, in XML by default, JSON for `f=json` and JSONP for `f=jsonp`.

#### Scenario: Ping in JSON

- **WHEN** an authenticated client calls `GET /dav/music/rest/ping?f=json&v=1.16.1&c=test`
- **THEN** the response is 200 JSON with `subsonic-response.status` `ok`, `version` `1.16.1`, `type` `stube` and `openSubsonic` true

#### Scenario: Legacy suffix and XML

- **WHEN** a client calls `/dav/music/rest/ping.view` without `f`
- **THEN** the response is XML in the namespace `http://subsonic.org/restapi`

#### Scenario: Form POST

- **WHEN** a client POSTs `u`, `p`, `v`, `c` and `f=json` as a form body to `/dav/music/rest/getAlbumList2` with `type=newest`
- **THEN** the response equals the GET form of the same call

#### Scenario: Extensions without authentication

- **WHEN** an unauthenticated client calls `getOpenSubsonicExtensions`
- **THEN** the response lists `apiKeyAuthentication` [1], `formPost` [1], `songLyrics` [1], `transcodeOffset` [1] and `indexBasedQueue` [1]

### Requirement: OpenSubsonic errors

Errors SHALL be answered with HTTP 200, `status: failed` and an `error` carrying `code` and `message`; the binary methods SHALL return their errors as XML. Methods outside the supported set SHALL return error code 0 with HTTP 404, and an invalid JSONP `callback` SHALL return error code 10.

#### Scenario: Unsupported method

- **WHEN** a client calls `/dav/music/rest/getPodcasts`
- **THEN** the response is HTTP 404 with a `subsonic-response` error code 0

#### Scenario: Invalid JSONP callback

- **WHEN** a client calls with `f=jsonp&callback=alert(1)`
- **THEN** the response carries error code 10 and no script

### Requirement: Authentication with app passwords

The mount SHALL authenticate only with Stube app passwords, either as `apiKey` per the `apiKeyAuthentication` extension or as `p` (clear or `enc:` hex) with `u` set to the account username, and SHALL never accept the account password. Verification SHALL apply identity's app-password state checks, failure throttling, household binding, module enablement and rate limits; reads SHALL require `music:read` and writes `music:write`.

#### Scenario: API key

- **WHEN** a client calls `ping` with `apiKey=stube_app_…` of a valid app password scoped `music:read music:write`
- **THEN** the response status is `ok` and the request acts as that account in the app password's household

#### Scenario: Plain password over TLS

- **WHEN** a client calls `ping` with `u=alice&p=enc:<hex of the app password>`
- **THEN** the response status is `ok`

#### Scenario: Account password refused

- **WHEN** a client calls `ping` with `u=alice&p=<alice's login password>`
- **THEN** the response carries error code 40

#### Scenario: Module disabled

- **WHEN** Music is disabled for the household of a valid app password and a client calls `ping`
- **THEN** the response carries error code 40

#### Scenario: Token info

- **WHEN** a client calls `tokenInfo` with a valid `apiKey`
- **THEN** the response contains the account's username

#### Scenario: Throttled guessing

- **WHEN** a client sends six wrong app passwords for one username within 15 minutes
- **THEN** further attempts for that username are refused with error code 40 until the window passes, even with a valid password

### Requirement: Unsupported and conflicting credentials

Salted-token authentication (`t`, `s`) SHALL NOT be supported and SHALL return error code 41 with a `helpUrl`. `u` together with `apiKey`, or several credential sets, SHALL return error 43; an invalid or revoked key error 44; a wrong username or password error 40; missing credentials error 10; a missing scope error 50.

#### Scenario: Token authentication refused

- **WHEN** a client calls `ping` with `u=alice&t=<md5>&s=<salt>`
- **THEN** the response carries error code 41 with a `helpUrl` explaining app passwords

#### Scenario: Username with API key

- **WHEN** a client sends `u=alice` together with `apiKey`
- **THEN** the response carries error code 43

#### Scenario: Revoked key

- **WHEN** a client uses an app password that was revoked
- **THEN** the response carries error code 44

#### Scenario: Read-only app password writes

- **WHEN** a client authenticated with an app password scoped only `music:read` calls `star`
- **THEN** the response carries error code 50 and nothing is starred

### Requirement: Browsing, list and search methods

The mount SHALL implement the system methods `ping`, `getLicense`, `getOpenSubsonicExtensions` and `tokenInfo`, the browsing, list and search methods listed in design D9 (from `getMusicFolders` to `search3`, plus `getUser`) through the REST API's service functions and authorization checks.

#### Scenario: Album list matches REST

- **WHEN** a member's Subsonic client calls `getAlbumList2?type=alphabeticalByName&size=50` and the member calls `GET /api/music/v1/albums?sort=title`
- **THEN** both return the same first 50 visible albums in the same order

#### Scenario: Invisible album

- **WHEN** member B's client calls `getAlbum` with the id of an album only in A's private folder
- **THEN** the response carries error code 70

#### Scenario: Directory browsing

- **WHEN** a client calls `getIndexes` and then `getMusicDirectory` with an artist id and then an album id
- **THEN** it receives the artist's albums and then the album's songs

#### Scenario: Search for sync

- **WHEN** a client calls `search3` with an empty `query`, `songCount=500` and `songOffset=0`
- **THEN** it receives the first 500 visible songs in a stable order

### Requirement: OpenSubsonic object fields

Songs, albums and artists SHALL carry every OpenSubsonic field Stube supports, including `musicBrainzId`, `mediaType`, `artists`, `albumArtists`, `displayArtist`, `genres`, `isCompilation`, `releaseTypes`, `replayGain`, `bitDepth`, `samplingRate`, `channelCount`, `sortName`, `discTitles`, `originalReleaseDate`, `played` and `userRating`, with empty or default values when there is no data.

#### Scenario: Compilation fields

- **WHEN** a client calls `getAlbum` for a compilation
- **THEN** the album has `isCompilation` true, `displayArtist` `Various Artists` and each song lists its own `artists`

### Requirement: Annotation, playlist, queue and scanning methods

The mount SHALL implement `star`, `unstar`, `setRating`, `scrobble`, `getPlaylists`, `getPlaylist`, `createPlaylist`, `updatePlaylist`, `deletePlaylist`, `getPlayQueue`, `savePlayQueue`, `getPlayQueueByIndex`, `savePlayQueueByIndex`, `getBookmarks`, `getScanStatus` and `startScan` through the REST API's service functions and authorization checks; playlist index parameters SHALL count only entries the caller can view.

#### Scenario: Star and scrobble

- **WHEN** a client calls `star?id=<track>` and then `scrobble?id=<track>&submission=true&time=<ms>`
- **THEN** the track is in the account's favourites and its play history over REST

#### Scenario: Now playing via scrobble

- **WHEN** a client calls `scrobble` with `submission=false`
- **THEN** the account's now-playing entry is set and no play is recorded

#### Scenario: Playlist index removal

- **WHEN** a client calls `updatePlaylist` with `songIndexToRemove=1` on a playlist whose second visible entry is t2
- **THEN** t2's entry is removed and entries the client cannot see are untouched

#### Scenario: Playlist owned by someone else

- **WHEN** a client with only `viewer` access calls `deletePlaylist`
- **THEN** the response carries error code 50 and the playlist remains

#### Scenario: Shared play queue

- **WHEN** a client calls `savePlayQueueByIndex` with three ids, `currentIndex=1` and `position=42000`
- **THEN** `GET /api/music/v1/queue` returns those tracks, index 1 and position 42000

#### Scenario: Scan by a non-admin

- **WHEN** a member without household `manage` calls `startScan`
- **THEN** the response carries error code 50

#### Scenario: Retried write

- **WHEN** a client repeats `star?id=<track>` after a network error
- **THEN** the track is starred once and the response status is `ok`

### Requirement: Streaming over OpenSubsonic

`stream` and `download` SHALL serve the same bytes as the REST stream endpoint for the same parameters, honouring `maxBitRate`, `format` (`raw`, `mp3`, `opus`, `aac`), `timeOffset` and `estimateContentLength`. Without `format` and within `maxBitRate` the original SHALL be served; when a needed transcode is unavailable or busy the original SHALL be served instead. Streaming SHALL NOT count as a play.

#### Scenario: Range on stream

- **WHEN** a client calls `stream?id=<track>` with `Range: bytes=0-1023`
- **THEN** the response is 206 with the first 1024 bytes of the original

#### Scenario: Transcode with offset

- **WHEN** a client calls `stream?id=<flac track>&format=mp3&maxBitRate=128&timeOffset=60`
- **THEN** the response is MP3 at 128 kbps starting 60 seconds in

#### Scenario: Estimated length

- **WHEN** a client calls `stream` with `format=mp3&maxBitRate=192&estimateContentLength=true` for a 200-second track
- **THEN** the response carries `Content-Length: 4800000`

#### Scenario: Busy transcoder falls back

- **WHEN** the transcode limit is reached and a client calls `stream` with `format=opus`
- **THEN** the original is served with status 200

#### Scenario: Invisible track

- **WHEN** member B's client calls `stream` for a track B cannot view
- **THEN** the response is an XML `subsonic-response` with error code 70 and no audio

### Requirement: Cover art and lyrics methods

`getCoverArt` SHALL accept artwork ids only and serve the nearest derived size not smaller than `size`; `getLyrics` and `getLyricsBySongId` SHALL serve embedded lyrics of tracks the caller can view.

#### Scenario: Lyrics

- **WHEN** a client calls `getLyricsBySongId` for a track with embedded synced lyrics
- **THEN** the response contains `structuredLyrics` with `synced` true and timed lines

#### Scenario: Cover art by artwork id

- **WHEN** a client calls `getCoverArt?id=<artwork id>&size=280`
- **THEN** the 300-pixel JPEG is returned

#### Scenario: Cover art by album id

- **WHEN** a client calls `getCoverArt` with an album id
- **THEN** the response is an XML `subsonic-response` with error code 70

#### Scenario: Cover art of an invisible album

- **WHEN** member B's client requests artwork used only by an album in A's private folder
- **THEN** the response is an XML `subsonic-response` with error code 70
