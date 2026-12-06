# Spec Delta

## Purpose

Gives each account its own way into the shared library: playlists it can share, favourites and ratings, listening history, now playing and a play queue that follows it across devices, all exportable and private by default.

## ADDED Requirements

### Requirement: Playlist ownership and roles

Any member with scope `music:write` SHALL be able to create a playlist and become its owner. Owners and editors SHALL be able to rename it and change its comment; only the owner SHALL be able to delete it. Playlists SHALL be shareable through the authorization sharing endpoints with the roles `viewer` and `editor`, and invisible to members without a role. `PATCH` and `DELETE` SHALL honour `If-Match` against the playlist's revision.

#### Scenario: Create a playlist

- **WHEN** a member calls `POST /api/music/v1/playlists` with `{name: "Road trip"}`
- **THEN** the response is 201 with the playlist, the member is its owner and `dev.stube.music.playlist.created` is emitted

#### Scenario: Create retried

- **WHEN** the same `POST /api/music/v1/playlists` is retried with the same `Idempotency-Key`
- **THEN** the stored response is replayed and only one playlist exists

#### Scenario: Create retried with a different body

- **WHEN** the same `Idempotency-Key` is reused with a different name
- **THEN** the response is 422 with problem type `urn:stube:problem:idempotency-key-reused`

#### Scenario: Unshared playlist is invisible

- **WHEN** a member without any role requests another member's private playlist
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Editor cannot delete

- **WHEN** an editor calls `DELETE /api/music/v1/playlists/{id}`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Playlist entries

Owners and editors SHALL be able to append, insert, move, remove and replace entries. Every added entry SHALL reference a track the editor can view, a playlist SHALL hold at most 10000 entries, and replacing the entries SHALL require an `If-Match` equal to the current revision.

#### Scenario: Append tracks

- **WHEN** the owner posts `{tracks: [t1, t2]}` to `/api/music/v1/playlists/{id}/entries`
- **THEN** the playlist ends with t1 then t2 and its revision increases

#### Scenario: Append a track the editor cannot view

- **WHEN** an editor appends a track id they cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the playlist is unchanged

#### Scenario: Viewer cannot edit

- **WHEN** a member with the `viewer` role posts entries to the playlist
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Stale revision

- **WHEN** a client calls `PUT /api/music/v1/playlists/{id}/entries` with an `If-Match` of an older revision
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed`

#### Scenario: Too many entries

- **WHEN** an append would make the playlist exceed 10000 entries
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to `tracks`

### Requirement: Hidden playlist entries

Playlist responses SHALL list only entries whose tracks the caller can view, with positions renumbered and no count of hidden entries. Replacing all entries SHALL fail while the playlist holds entries the caller cannot view.

#### Scenario: Hidden entries filtered

- **WHEN** a playlist shared with B contains three tracks, one from A's private folder
- **THEN** B sees two entries at positions 0 and 1 and nothing indicates a third

#### Scenario: Replacement blocked by hidden entries

- **WHEN** editor B calls `PUT /api/music/v1/playlists/{id}/entries` with a matching `If-Match` while the playlist holds an entry B cannot view
- **THEN** the response is 409 with problem type `urn:stube:problem:music:playlist-has-hidden-entries` and the playlist is unchanged

### Requirement: Playlists over MCP

The MCP tools `music_list_playlists`, `music_get_playlist`, `music_create_playlist`, `music_update_playlist`, `music_add_playlist_entries`, `music_move_playlist_entry`, `music_remove_playlist_entries`, `music_set_playlist_entries` and `music_delete_playlist` SHALL call the same service functions and checks as REST; the removing, replacing and deleting tools SHALL be destructive and need confirmation.

#### Scenario: REST and MCP show the same playlist

- **WHEN** a member calls `GET /api/music/v1/playlists/{id}` and the member's agent calls `music_get_playlist`
- **THEN** both return the same name, revision and visible entries

#### Scenario: Destructive tool needs confirmation

- **WHEN** an agent calls `music_delete_playlist` from a client that cannot elicit and has no unattended-write approval
- **THEN** the tool fails with problem type `urn:stube:problem:mcp:confirmation-required` and the playlist still exists

### Requirement: Favourites and ratings

An account SHALL be able to star and unstar tracks, albums and artists it can view, and rate them from 1 to 5 (0 clears), through `PUT`/`DELETE /api/music/v1/favourites/{object}`, `PUT /api/music/v1/ratings/{object}` and the MCP tools `music_set_favourite`, `music_unset_favourite`, `music_set_rating`; `GET /api/music/v1/favourites` and `music_list_favourites` SHALL return only the caller's visible favourites. Favourites and ratings SHALL NOT be visible to other accounts.

#### Scenario: Star an album

- **WHEN** a member calls `PUT /api/music/v1/favourites/stube:music:album:<uuid>`
- **THEN** the album appears in `GET /api/music/v1/favourites` with `starred_at`

#### Scenario: Star retried

- **WHEN** the same `PUT` is retried with the same `Idempotency-Key`
- **THEN** the stored response is replayed and `starred_at` is unchanged

#### Scenario: Star an invisible track

- **WHEN** a member stars a track they cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Favourites are private

- **WHEN** member A starred ten tracks and member B lists favourites
- **THEN** B's list does not contain A's stars

#### Scenario: Rating out of range

- **WHEN** a member sends `{rating: 7}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to `/rating`

#### Scenario: REST and MCP agree on favourites

- **WHEN** a member lists favourites over REST and the member's agent calls `music_list_favourites`
- **THEN** both return the same objects in the same order

### Requirement: Play history

`POST /api/music/v1/plays` with `submission: true` SHALL record a play for the caller of a track the caller can view, at `played_at` (default now, at most 5 minutes ahead), with the track's title, artists, album, duration and MusicBrainz ids; the same track and `played_at` SHALL be recorded once. `GET /api/music/v1/plays` and `music_list_plays` SHALL return the caller's history newest first; `DELETE /api/music/v1/plays` and `music_clear_plays` SHALL delete it.

#### Scenario: Record a play

- **WHEN** the web player posts `{track: t, submission: true}`
- **THEN** the play appears first in the caller's history and the track's `play_count` for the caller increases by one

#### Scenario: Duplicate scrobble

- **WHEN** the same play is posted twice with the same `played_at`, without an `Idempotency-Key`
- **THEN** the history contains it once

#### Scenario: Play retried with Idempotency-Key

- **WHEN** a play is posted with `played_at` omitted and retried with the same `Idempotency-Key`
- **THEN** the stored response is replayed and one play is recorded

#### Scenario: Play of an invisible track

- **WHEN** a member posts a play for a track they cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and nothing is recorded

#### Scenario: History is private

- **WHEN** member B calls `GET /api/music/v1/plays`
- **THEN** none of member A's plays are listed

#### Scenario: History over REST and MCP

- **WHEN** a member calls `GET /api/music/v1/plays` and the member's agent calls `music_list_plays`
- **THEN** both return the same plays in the same order

#### Scenario: Clearing history requires confirmation over MCP

- **WHEN** an agent calls `music_clear_plays` and the user declines the confirmation
- **THEN** the tool fails with problem type `urn:stube:problem:mcp:confirmation-declined` and the history is unchanged

#### Scenario: Clear history retried

- **WHEN** `DELETE /api/music/v1/plays` is retried with the same `Idempotency-Key`
- **THEN** the stored 204 is replayed

### Requirement: Now playing

`submission: false` SHALL set only the caller's now-playing entry, for 10 minutes. `GET /api/music/v1/now-playing` and `music_get_now_playing` SHALL return the caller's entry plus entries of members whose account setting `share_now_playing` is true and whose track the caller can view.

#### Scenario: Now playing not shared by default

- **WHEN** A is playing a track and has not enabled `share_now_playing`, and B calls `GET /api/music/v1/now-playing`
- **THEN** B's response does not include A

#### Scenario: Now playing shared

- **WHEN** A enabled `share_now_playing` and B can view A's current track
- **THEN** B's now-playing response includes A's entry

### Requirement: Saved play queue

Each account SHALL have one saved play queue per household (up to 5000 track ids, the current index and position in milliseconds), read with `GET /api/music/v1/queue` or `music_get_queue` and replaced with `PUT /api/music/v1/queue` or `music_set_queue`, shared with the OpenSubsonic play-queue methods. Track ids the caller cannot view SHALL be refused on write and omitted on read.

#### Scenario: Resume on another device

- **WHEN** the web player saves a queue with current index 3 at 61000 ms and a Subsonic client calls `getPlayQueue`
- **THEN** the client receives the same entries, current track and position

#### Scenario: Queue with an invisible track

- **WHEN** a member puts a queue containing a track id they cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the saved queue is unchanged

#### Scenario: Queue retried

- **WHEN** `PUT /api/music/v1/queue` is retried with the same `Idempotency-Key`
- **THEN** the stored response is replayed

#### Scenario: Queue over REST and MCP

- **WHEN** an agent calls `music_set_queue` with an album's tracks and the member then calls `GET /api/music/v1/queue`
- **THEN** the REST response lists the tracks the agent set

### Requirement: Departed members

When `dev.stube.core.membership.removed` arrives for an account and household, the module SHALL delete that account's favourites, ratings, plays and queue in the household and SHALL transfer ownership of its playlists to the household's earliest owner.

#### Scenario: Member leaves

- **WHEN** member A, owner of two playlists, is removed from household H
- **THEN** A's history, favourites and queue in H are gone and the two playlists are owned by H's earliest owner

### Requirement: Export

The module SHALL contribute an exporter writing `music/playlists/<name>-<id8>.m3u8` (Extended M3U, UTF-8, entries as paths relative to the archive's `files/` tree), `music/favourites.json` and `music/listens.jsonl` in the ListenBrainz listen format. An account export SHALL include the playlists the account owns and its own favourites and plays; a household export SHALL include every playlist and the requester's own favourites and plays, and no other member's favourites or plays.

#### Scenario: Playlist exported as M3U8

- **WHEN** an account export runs for an owner of the playlist `Road trip` with two managed tracks
- **THEN** the ZIP contains `music/playlists/Road trip-<id8>.m3u8` starting with `#EXTM3U` and two `#EXTINF` entries whose paths point to `files/<space dir>/<path>`

#### Scenario: Other members' history excluded

- **WHEN** the household owner runs a household export
- **THEN** `music/listens.jsonl` contains only the owner's plays

### Requirement: Module purge

Purging the module's data for a household SHALL delete every `m_music` row of the household and the household's transcode cache directory; Music's artwork blob references, authorization tuples and search documents SHALL be removed by their owners' purge subscribers.

#### Scenario: Purge then re-enable

- **WHEN** a household owner disables Music, purges its data and enables it again
- **THEN** playlists, favourites and history are gone, and the library is rebuilt from Files by the backfill
