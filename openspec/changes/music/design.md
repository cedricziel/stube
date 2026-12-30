# Design: music

## Context

The MVP brief makes Music one of three must-have modules: a library built from audio tags, a web player with a persistent mini-player, and an OpenSubsonic API so existing music apps work (brief decision 8). This change specifies the `music` module (`server/crates/stube-music`, `kind = "module"`) on top of the eight core changes, plus one small core addition: the provider for the reserved `scratch` capability, which core-foundation names (D2, R66) but no change provides.

It builds on:

- core-foundation: `Module`, `Manifest`, `ModuleCtx`, `TxScope`, RLS helpers, forward-only schema-only migrations (D5, D6), `ObjectResolver` (D15), `ClientSurface` and `SettingsSchema` (D14, D16), `Exporter` and `PurgeHook` (D17, D14), `SnapshotSource`/`backfill` (D3), the reserved `Capability::Scratch` (D2), and the Music walkthrough.
- api-gateway: `RouteSpec`, `ProtocolSpec`, `RouteMeta { streaming, idempotency, auth, error_format }`, the idempotency layer, OpenAPI and the Dart client.
- identity: app passwords (`stube_app_…`, household-bound, scoped, Basic on `/dav/` only) and `AppPasswordVerifier`; `dev.stube.core.membership.removed`.
- authorization: `Authz`, `AuthzTypeDef` with `Arrow` terms, share roles, `remove_object`.
- jobs-and-events: `JobKind`, `EventType`, `EventSubscriber` with `backfill: true` (D12), client SSE with `read_permission`.
- mcp-host: `ToolSpec`, `ResourceSpec`, `ParityCase`/`ParityExemption`, confirmation, idempotency.
- blob-storage: `Blobs::put/read/reference/release`, `ByteRange`, `Grant`, path hints, the `blobs:range-not-satisfiable` problem.
- search-and-activity: `SearchSource`, `DocumentSource`, `Search::index/remove`.

Other MVP changes (`files`, `client-architecture`, `mobile-apps`, `distribution`) are written in parallel; this design relies only on the brief's binding decisions for them and lists what it needs under "Cross-change needs".

## Goals / Non-Goals

**Goals:**

- A household music library that appears without user action from the audio files in Files (managed files now, external mounts with #2824), stays current as files change, and never stores a second copy of the audio.
- Correct metadata from real-world tags: ID3v2.3/2.4, Vorbis comments (FLAC, Ogg Vorbis, Opus), MP4 atoms, FLAC metadata blocks; MusicBrainz ids; multi-artist credits; compilations.
- Playback that works in every browser and in Subsonic clients: byte-range streaming of originals and on-the-fly transcoding with a bounded cache.
- One authorization model: a track is visible exactly when its source file is.
- REST and MCP with parity; an OpenSubsonic endpoint set that common clients (Symfonium, Feishin, Tempo, Substreamer, play:Sub, DSub, Supersonic, Sonixd) need for browsing, playback, stars, scrobbles, playlists and play queues.
- A web UI whose player outlives the Music window.

**Non-Goals:**

- Fetching anything from the internet: no MusicBrainz, Last.fm, ListenBrainz or lyrics lookups, no artist images or biographies (no `http_outbound`). `getArtistInfo*`/`getAlbumInfo*` answer with empty biographies.
- Writing tags back into files; editing metadata in Stube (tags in files stay the single source).
- Podcasts, internet radio, jukebox, chat, video, HLS, Subsonic user management and Subsonic shares; the OpenSubsonic `transcoding`, `playbackReport` and `sonicSimilarity` extensions.
- Legacy Subsonic salted-token authentication (`t`/`s`), decided in D9.
- Gapless playback, crossfade, ReplayGain normalisation in the web player (ReplayGain values are stored and served).
- Sidecar `.lrc` lyrics and `.cue` sheets (embedded lyrics only).
- Smart playlists, recommendations, "similar" lists (`getSimilarSongs*` return empty lists).
- Live remote control between devices (the saved play queue is shared; live control is not).
- Native Flutter music UI; the General app hosts the web bundle (brief decision 7).

## Decisions

### D1. Placement and crate

Music is a module, not core. `server/crates/stube-music` (`kind = "module"`) depends on `stube-sdk` and pure crates only: `lofty` (tag and audio-property parsing, pure Rust, no C bindings), `image` (artwork decoding and resizing, JPEG/PNG/WebP decoders only), `quick-xml` (Subsonic XML), `unicode-normalization`. Transcoding runs the external `ffmpeg` binary as a subprocess (D8); no FFmpeg library is linked, so licensing stays at the process boundary and a missing binary only disables transcoding.

The web UI lives in `server/crates/stube-music/web/` (Svelte 5, Vite, TypeScript) and is embedded into the crate as the module bundle defined by client-architecture (brief decision 4).

The one core addition is the `scratch` provider (D16). It belongs in the core because it implements a capability the core reserved, and three MVP consumers need it: Music (transcode cache, seekable copies), Photos (video poster frames and HEIC conversion working files) and photo-intelligence (model input staging).

### D2. Manifest and contributions

```rust
Manifest::new("music", env!("CARGO_PKG_VERSION"))
    .contract("^1.1")                       // the minor that contains both `Content` and `Scratch` (D16, F25)
    .capabilities(&[Db, Blobs, Authz, Events, Jobs, Mcp, Scratch])
    // `search` joins the list with the group that first uses it: the server provides a
    // capability only once its change has landed, and a declared capability without a
    // provider aborts startup (amended at implementation).
    .content_reads(&["files/file"])         // explicit, shown in the household Apps admin (reconciliation F21)
    .protocols(&[])                         // `opensubsonic` joins with D9, the group that serves it
    .default_enabled(true)
```

Contract range (reconciliation F25): each core addition is "the next minor" of `MODULE_CONTRACT_VERSION`, taken in landing order (the first to land is 1.1.0). Music requires the minor that contains both Files' `Content` service and this change's `Scratch` service; both landed in 1.1.0, so Music declares `^1.1`. A capability or protocol is declared by the group that first uses it (amended at implementation), as Files does: `search` joins when the server provides it and `opensubsonic` with D9's protocol routes, so discovery and the household Apps admin never advertise what a build does not serve.

No `requires`: Music learns about files only from events (like Photos). No `activity`: library changes are machine-made and would flood the feed; playlist edits are too minor for it in the MVP.

| contribution                         | items                                                                                                                                                                                   |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `RouteSpec` (major 1)                | the REST table in D10                                                                                                                                                                   |
| `ProtocolSpec`                       | `/dav/music/rest/{method}` and `/dav/music/rest/{method}.view`, methods GET and POST, `streaming: true`, `auth: Delegated`, `error_format: Raw` (D9)                                     |
| `AuthzTypeDef`                       | `music/track`, `music/album`, `music/artist`, `music/playlist` (D7)                                                                                                                     |
| `ObjectResolver`                     | one per type (D7)                                                                                                                                                                       |
| `EventType`                          | `dev.stube.music.{track,album,artist,playlist}.{created,updated,deleted}`, `dev.stube.music.track.trashed` (D13)                                                                                                         |
| `EventSubscriber`                    | `music.files` (`dev.stube.files.file.snapshot`, `backfill: true`), `music.files-live` (`dev.stube.files.file.*`, `dev.stube.files.folder.moved`, `…updated`), `music.membership` (`dev.stube.core.membership.removed`)      |
| `JobKind`                            | `music.index` (queue `media`, lease 5 min, 5 attempts), `music.album-refresh` (queue `media`, lease 1 min), `music.artwork` (queue `media`, lease 2 min), `music.covers` (every 15 min per household: queues `music.artwork` when that has not seen an album since migration 8, D6), `music.rescan` (queue `media`), `music.catch-up` (recurring, default queue, D5), `music.mounted` (recurring every 5 min and after events, queue `music-mounted` with one job at a time, lease 10 min, D5) |
| `SearchSource`                       | the four types (D12)                                                                                                                                                                    |
| `ToolSpec`, `ResourceSpec`, `ParityExemption` | D11                                                                                                                                                                            |
| `ClientSurface`                      | D15                                                                                                                                                                                     |
| `SettingsSchema`                     | account: `stream_format`, `max_bitrate_kbps`, `share_now_playing` (D17)                                                                                                                 |
| `Exporter`                           | `m3u8`, `json`, `listenbrainz-jsonl` (D14)                                                                                                                                              |
| `PurgeHook`                          | default table purge plus the household's transcode cache directory (D14)                                                                                                                |

No `SnapshotSource`: no module derives data from music objects in the MVP.

### D3. Source content through `ctx.content()`

A track's bytes live in Files, managed or on an external mount (brief decisions 2 and 3). Music reads **every** file's content, managed and external alike, through the SDK's object content service (Files D15): `ctx.content().read(scope, &file_gid, range)` returns `ContentRead { meta: {size, media_type, etag, modified_at}, range, body }`. Music stores only the file's id (`file_id`), never a blob hash, mount id or path on the host, and holds no blob reference to the audio (reconciliation F13). The manifest declares `content_reads: ["files/file"]` (F21), and the `music.files` subscriber is the declared consumer that lets job and event scopes read; request paths read with the caller's `TxScope`, so the service checks the caller's `view` on the file. Files does not serve external files to other modules until #2824, so those tracks are not indexed yet.

`RangedSource` adapts `Content::read` to `std::io::Read + Seek` for `lofty` with a 256 KiB block cache and at most 64 range reads per parse, so tag reading fetches the head and tail of a file, not the whole file. `files:mount-unavailable` (an offline mount, or an entry that vanished underneath) maps to 503 `urn:stube:problem:music:source-unavailable`; the track stays in the library. `meta.etag` is the content version Music keys caches and `ETag`s on (D8).

### D4. Schema `m_music` (migration `0001_music.sql`)

Every table carries `household_id uuid NOT NULL`, leads its primary key with it and is protected with `SELECT core.enable_tenant_isolation('<table>')`. Foreign keys are composite `(household_id, …)`.

```sql
CREATE TABLE artists (
  household_id uuid NOT NULL, id uuid NOT NULL,
  name text NOT NULL, sort_name text NOT NULL, name_key text NOT NULL,   -- NFKC, case-folded, whitespace collapsed
  mbid uuid, kind text NOT NULL DEFAULT 'normal' CHECK (kind IN ('normal','various','unknown')),
  artwork_id uuid, revision bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id));
CREATE UNIQUE INDEX artists_mbid ON artists (household_id, mbid) WHERE mbid IS NOT NULL;
CREATE UNIQUE INDEX artists_name ON artists (household_id, name_key) WHERE mbid IS NULL;

CREATE TABLE artwork (
  household_id uuid NOT NULL, id uuid NOT NULL,
  content_hash text NOT NULL,                 -- BLAKE3 of the original image bytes
  origin text NOT NULL CHECK (origin IN ('embedded','folder')),
  origin_file_id uuid NOT NULL,               -- audio file (embedded) or image file (folder)
  original_blob text,                         -- embedded: blob put by Music; folder: NULL (read via the image file)
  mime text NOT NULL, width integer NOT NULL, height integer NOT NULL,
  sizes jsonb NOT NULL DEFAULT '{}',          -- {"128": "<blake3>", "300": "…", "600": "…", "1200": "…"}
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, content_hash));

CREATE TABLE albums (
  household_id uuid NOT NULL, id uuid NOT NULL,
  album_key text NOT NULL,                    -- D6
  title text NOT NULL, sort_title text NOT NULL, title_key text NOT NULL,
  mbid_release uuid, mbid_release_group uuid,
  year smallint, release_date text, original_date text,   -- ISO 8601 partial dates as tagged
  compilation boolean NOT NULL DEFAULT false, release_types text[] NOT NULL DEFAULT '{}',
  record_labels text[] NOT NULL DEFAULT '{}', genres text[] NOT NULL DEFAULT '{}',
  folder_path text NOT NULL, artwork_id uuid,
  track_count integer NOT NULL DEFAULT 0, duration_ms bigint NOT NULL DEFAULT 0,
  revision bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, album_key));

CREATE TABLE album_artists (
  household_id uuid NOT NULL, album_id uuid NOT NULL, position smallint NOT NULL, artist_id uuid NOT NULL,
  PRIMARY KEY (household_id, album_id, position),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE,
  FOREIGN KEY (household_id, artist_id) REFERENCES artists);

CREATE TABLE tracks (
  household_id uuid NOT NULL, id uuid NOT NULL,
  file_id uuid NOT NULL, file_version bigint NOT NULL,          -- stube:files:file:<file_id>, subject_version
  content_etag text,                                            -- ContentMeta.etag at the last parse
  space_id uuid NOT NULL, folder_id uuid NOT NULL,              -- from event data `space`, `parent`
  size bigint NOT NULL, mime text NOT NULL, folder_path text NOT NULL, file_name text NOT NULL,
  trashed_at timestamptz,                                       -- set on files.file.trashed, cleared on restored
  state text NOT NULL CHECK (state IN ('pending','indexed','failed')), error_code text,
  tag_status text NOT NULL DEFAULT 'none' CHECK (tag_status IN ('none','partial','full')),
  container text, codec text, duration_ms integer, bitrate_kbps integer, sample_rate integer,
  bit_depth smallint, channels smallint, seekable_input_required boolean NOT NULL DEFAULT false,
  title text NOT NULL, sort_title text NOT NULL, title_key text NOT NULL,
  album_id uuid, disc_no smallint, disc_total smallint, disc_subtitle text, track_no smallint, track_total smallint,
  year smallint, release_date text, original_date text, genres text[] NOT NULL DEFAULT '{}',
  bpm smallint, comment text, isrc text[] NOT NULL DEFAULT '{}',
  mbid_recording uuid, mbid_track uuid, replay_gain jsonb, lyrics jsonb,
  explicit text CHECK (explicit IN ('explicit','clean')), tag_metadata jsonb NOT NULL DEFAULT '{}', artwork_id uuid,
  revision bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, file_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums);
CREATE INDEX tracks_album ON tracks (household_id, album_id, disc_no, track_no);
CREATE INDEX tracks_folder ON tracks (household_id, space_id, folder_path);
CREATE INDEX tracks_live ON tracks (household_id, album_id) WHERE trashed_at IS NULL;
CREATE INDEX tracks_title ON tracks (household_id, title_key);
CREATE INDEX tracks_genres ON tracks USING gin (household_id, genres);   -- btree_gin (search-and-activity requires it)

CREATE TABLE track_artists (
  household_id uuid NOT NULL, track_id uuid NOT NULL,
  role text NOT NULL CHECK (role IN ('artist','composer')), position smallint NOT NULL,
  artist_id uuid NOT NULL, credited_name text NOT NULL,
  PRIMARY KEY (household_id, track_id, role, position),
  FOREIGN KEY (household_id, track_id) REFERENCES tracks ON DELETE CASCADE,
  FOREIGN KEY (household_id, artist_id) REFERENCES artists);
CREATE INDEX track_artists_artist ON track_artists (household_id, artist_id);

CREATE TABLE folder_images (
  household_id uuid NOT NULL, file_id uuid NOT NULL, file_version bigint NOT NULL,
  space_id uuid NOT NULL, folder_id uuid NOT NULL, folder_path text NOT NULL,
  role text NOT NULL CHECK (role IN ('album','artist')), priority smallint NOT NULL,
  content_etag text, size bigint NOT NULL, trashed_at timestamptz,
  PRIMARY KEY (household_id, file_id));
CREATE INDEX folder_images_path ON folder_images (household_id, space_id, folder_path, priority);

CREATE TABLE playlists (
  household_id uuid NOT NULL, id uuid NOT NULL, owner_account_id uuid NOT NULL,
  name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 200), comment text CHECK (length(comment) <= 2000),
  entry_count integer NOT NULL DEFAULT 0, revision bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id));

CREATE TABLE playlist_entries (
  household_id uuid NOT NULL, playlist_id uuid NOT NULL, entry_id uuid NOT NULL,
  position integer NOT NULL, track_id uuid NOT NULL, added_by uuid, added_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, playlist_id, entry_id),
  UNIQUE (household_id, playlist_id, position) DEFERRABLE INITIALLY DEFERRED,
  FOREIGN KEY (household_id, playlist_id) REFERENCES playlists ON DELETE CASCADE);
CREATE INDEX playlist_entries_track ON playlist_entries (household_id, track_id);

CREATE TABLE annotations (                    -- per account: stars and ratings
  household_id uuid NOT NULL, account_id uuid NOT NULL,
  object_type text NOT NULL CHECK (object_type IN ('track','album','artist')), object_id uuid NOT NULL,
  starred_at timestamptz, rating smallint CHECK (rating BETWEEN 1 AND 5),
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, account_id, object_type, object_id),
  CHECK (starred_at IS NOT NULL OR rating IS NOT NULL));

CREATE TABLE plays (                          -- per account listening history
  household_id uuid NOT NULL, id uuid NOT NULL, account_id uuid NOT NULL,
  track_id uuid,                              -- NULL after the track is removed; metadata stays
  played_at timestamptz NOT NULL, client_id text,
  meta jsonb NOT NULL,                        -- {title, artists[], album, duration_ms, recording_mbid?, release_mbid?}
  PRIMARY KEY (household_id, id),
  UNIQUE (household_id, account_id, track_id, played_at));
CREATE INDEX plays_account ON plays (household_id, account_id, played_at DESC);
CREATE INDEX plays_track ON plays (household_id, track_id);

CREATE TABLE play_queues (                    -- one saved queue per account
  household_id uuid NOT NULL, account_id uuid NOT NULL,
  track_ids uuid[] NOT NULL CHECK (cardinality(track_ids) <= 5000),
  current_index integer NOT NULL DEFAULT 0, position_ms bigint NOT NULL DEFAULT 0,
  changed_at timestamptz NOT NULL DEFAULT now(), changed_by text, revision bigint NOT NULL DEFAULT 0,
  PRIMARY KEY (household_id, account_id));

SELECT core.enable_tenant_isolation('artists');        -- … and every table above
```

Paths are per Files space, so every path lookup is keyed by `(space_id, folder_path)`. `artwork.content_hash` is the BLAKE3 of Music's own artwork blob, not of any Files content. `artwork_id` columns are plain `uuid` (no foreign key) because artwork rows are replaced independently; the album-refresh job repairs dangling ids. Play counts and last-played times come from `plays` by index; there is no counter column to drift.

### D5. Library pipeline

```
files event ──► music.files subscriber (DeliveryTx) ──► upsert tracks row (pending) + blob/authz refs
                                                       └► enqueue music.index {file_id}  (dedup index:<file_id>)
music.index job ──► read head/tail via ctx.content() ──► lofty parse ──► normalise (D6)
                └► one HouseholdTx: track fields, artists, album assignment, artwork link,
                   authz tuples, search doc, events ──► enqueue music.album-refresh {album} (dedup)
```

**Filter.** The subscriber matches `dev.stube.files.file.*` (`created`, `updated`, `moved`, `trashed`, `restored`, `deleted`, and the `.snapshot` records) and acts on files whose MIME type is in the audio allowlist (`audio/mpeg`, `audio/flac`, `audio/x-flac`, `audio/ogg`, `audio/opus`, `audio/vorbis`, `application/ogg`, `audio/mp4`, `audio/x-m4a`, `audio/aac`, `audio/wav`, `audio/x-wav`, `audio/aiff`, `audio/x-aiff`, `audio/x-ape`, `audio/wavpack`, `audio/x-wavpack`, `audio/x-ms-wma`) or whose name matches a folder-image pattern (D6). Everything else is acknowledged and ignored. `.snapshot` records from the backfill are handled exactly like `created`.

**Ordering and idempotency.** Each file event carries `subject_version`. The handler ignores an event whose version is lower than or equal to the stored `file_version` (snapshot records may repeat a version; equal versions are no-ops), so redelivery and the backfill/live overlap (jobs-and-events D12) are harmless.

**Created/updated/snapshot.** In the delivery transaction: upsert the `tracks` row keyed by `file_id` from event data `{id, space, parent, name, path, media_type, size, content_version, live}` (new rows get `id = Id::new()`, `state = 'pending'`, `title` = file name without extension; a snapshot record with `live: false` is stored with `trashed_at` set); write the authz tuple `music/track:T#source@files/file:F` through the job/event-scope write path (Files group "Core: writes from job and event scopes", reconciliation F3); enqueue `music.index`. When only the name or folder changed (`changed` without `content`), the job is still enqueued (folder-based album keys may change) but skips the parse. Files in mounted folders never get this job, see "Mounted files".

**Renamed** (`file.updated` with `changed` containing `name`, reconciliation Part C "Renames"). Updates `file_name` and `folder_path` from `path`, bumps `revision`, and for a managed file enqueues `music.index` with `reparse: false`, so a file-name title fallback follows the new name without re-reading content. For a mounted file the event does this itself, without a job. Group 10 owns SearchSource and adds document resubmission when it registers that source. A `file.updated` whose `changed` contains `content` re-parses.

**Mounted files** (`origin: external`, `files` D29). They get no `music.index` job each. The rows are the list: `state = 'pending'`, or `reread` for a song that is in the library already and changed or is part of a rescan. An event queues one `music.mounted` job for the household; the schedule, every 5 minutes, finds a disk that came back. `dev.stube.files.mount.updated` queues it too, unless the mount is switched off or `unavailable`, so songs are read soon after somebody turns the switch on. It has a subscriber of its own, because in the lane of the files it would wait behind every song a scan just found. The job takes the song that was tried longest ago, never tried first, and among those in folder order. When the content answers `source-unavailable`, the whole folder goes behind all others. So a disk that is away costs one question per folder: with F such folders, the songs of every other disk have their turn after at most F / 200 jobs that follow one another, also when an event starts a new run in between. A disk that hangs instead of refusing makes each question wait 10 seconds, so a job then asks about 18 folders. After 200 songs or 3 minutes the job queues itself again with the start of the run, so each song is tried once per run. An attempt counts when it begins, so that a song which takes the server down counts too; an answer `source-unavailable` takes it back, and a good read starts over. A planned restart rarely costs an attempt: the song at hand has the shutdown grace (30 seconds) to finish, and one that does not finish goes behind all others. Only five attempts without a good read in between count against a song, so restarts do not add up over time. The fifth attempt without a result marks the song `failed`. A renamed or moved song keeps its content, so its title and album follow in the event itself, without a job. The albums are refreshed once at the end of each job. `music.artwork` leaves albums with mounted songs alone, because each refresh would read all their pictures again; covers come with a step of their own. A row from before migration 0007 has no `origin`; one that was never read is treated as mounted until its content says otherwise.

**Moved.** Updates `space_id`, `folder_id`, `folder_path` and `file_name`, bumps `revision`, and for a managed file re-enqueues `music.index` with `reparse: false`. For a mounted file the event refreshes title and album itself, without a job.

**Trashed** (reconciliation F8). Files keeps the file's `parent` tuple on trash, so `source->view` stays true; Music therefore hides the track itself: it sets `trashed_at` and publishes `track.trashed`. It is not `track.deleted`: the core takes that as final and keeps the ID out of search, so a restored track would not be found. Group 10 removes the search document, and group 8.2 enqueues `music.album-refresh` for the album and artists after those services exist. The row, its annotations and its playlist entries are kept. Every listing, detail, stream, artwork, Subsonic and MCP path filters `trashed_at IS NULL` and answers 404 (Subsonic error 70) for a trashed track; playlist entries and queue items pointing at a trashed track are omitted like invisible entries; plays of it stay in history. Albums and artists count only live tracks and are hidden while they have none; they are deleted only when their last track row is deleted.

**Restored.** Clears `trashed_at` and publishes `track.created`; annotations and playlist entries reappear. Group 10 resubmits the search document, and group 8.2 enqueues the album refresh after those services exist. A file trashed and restored before Music processed either event converges, because both handlers apply the event's `live` value at a newer `subject_version`.

**Deleted** (permanent deletion, external entry gone, mount detached). The event may have the `subject_version` the track already has. Deletes the track row (cascade to `track_artists`), deletes its playlist entries and annotations, sets `plays.track_id = NULL`, calls `Authz::remove_object` through the job/event-scope path, and publishes `track.deleted`, also for a track that was already trashed. Group 10 removes the search document, and group 8.2 enqueues `music.album-refresh` for the album and each credited artist after those services exist.

**While Music was off.** Files' events pass Music by, and turning it on again replays only the files that exist. `music.catch-up`, built on `stube_sdk::catch_up` like Photos' (photos SA-12), then asks Files about the file of every track and folder image with `Content::presence` (files D15). `gone` runs the code of `file.deleted`, and `trashed` hides the track or image without a new version, so any later event of the file still counts. Every other answer, and an error, keeps them. It runs once for what is left from before, and again each time Music is turned on. A file restored meanwhile comes back with the replay. A hidden image may be one that is no cover, so `present` shows only what the same run hid.

**Folder events** (`music.files-live`, in one lane with the file events, so that a rename cannot overtake the upload before it; data per Files, reconciliation F9: `{id, space, parent, name, path, old_path, old_parent}`). `folder.moved` and `folder.updated` whose `changed` contains `name` or `path` (a rename) rewrite the `folder_path` prefix `old_path` → `path` of tracks and folder images in that space in one statement. Group 8.2 enqueues album refreshes for affected albums after it registers `music.album-refresh`. An event without `old_path`, from before files 38.1, changes nothing and is not an error. `folder.deleted` is not consumed: Files publishes `file.deleted` for every file first, and a stored path may belong to another folder by then.

**Repeated places.** Files repeats where a file is after such an event (files D10): `file.moved` with an empty `changed`, no `old_path` and the version Music already stored. The new folder path goes to every track and folder image with the same `folder_id` in that space in one statement, so an album is never split and its cover stays beside it. The refresh that follows (`music.album-refresh {places: true}`) reads no file. It asks for `music.artwork` only when a live track is in another album than before, or when an album or artist has no picture and a folder image now counts for it. An event whose path Music already has does nothing, so a folder is updated once and not once per file. An event with a version Music does not have is ignored: the change that made that version has its own event, which may bring new content.

**Index job.** Runs `lofty` in `spawn_blocking` with `ParseOptions` limits (no picture larger than 20 MiB, allocation limit 64 MiB, 30 s budget), then opens one `HouseholdTx` and re-reads the track row `FOR UPDATE`; if `file_version` advanced since the job read it, the job exits `Done` (the newer event enqueued another run). Outcomes: tags parsed (`indexed`, `tag_status = full|partial`), no tags (`indexed`, `none`, file-name fallbacks), unreadable (`failed`, `error_code` `tags-unreadable`, the track stays playable with fallbacks), source unavailable (`Retry`). The job detects MP4/M4A files whose `moov` atom follows `mdat` and sets `seekable_input_required` (D8). A completed fallback-title refresh publishes the updated track and replaces its search document in the same transaction.

**Raw metadata for assembly.** The index job persists the bounded, normalized album and artist tag fields in `tracks.tag_metadata` as JSONB. Group 8.2 consumes this cache to assemble album and artist rows without reading the file again. It contains tag values only; content bytes and embedded picture bytes are never stored there.

**Album refresh job.** Recomputes an album's `track_count`, `duration_ms`, union of genres, compilation flag, album artists, artwork choice (D6) and the album's authz tuples; deletes the album (and publishes `album.deleted`) when no tracks remain; likewise deletes artists with no album credit and no track credit. It is deduplicated per album/artist, so a 500-track import triggers one refresh per album. Album revision advances when scalar metadata or ordered album-artist credits change. Track revision and publication advance only when album assignment or ordered track credits change.

**Rescan.** `POST /library/rescan` (household `manage`) enqueues `music.rescan`, which processes one page and transactionally enqueues each `music.index {reparse: true}` plus a continuation carrying the last committed track ID. A retry resumes from its page cursor. Forced reparses use a separate dedup key from fallback-only index requests. Discovery of files Music never heard of is the backfill's job, not rescan's.

### D6. Tag normalisation, grouping, multi-artist, compilations, artwork

**Field mapping** (first non-empty source wins, per format):

| field                 | ID3v2.3/2.4                         | Vorbis comment (FLAC, Ogg, Opus)        | MP4                                      |
| --------------------- | ----------------------------------- | --------------------------------------- | ---------------------------------------- |
| title                 | `TIT2`                              | `TITLE`                                 | `©nam`                                   |
| artist credit         | `TPE1`                              | `ARTIST`                                | `©ART`                                   |
| artists (multi)       | `TXXX:ARTISTS`, multi-value `TPE1`  | `ARTISTS`, repeated `ARTIST`            | `----:com.apple.iTunes:ARTISTS`          |
| album artist(s)       | `TPE2`, `TXXX:ALBUMARTISTS`         | `ALBUMARTIST`, `ALBUMARTISTS`           | `aART`                                   |
| album                 | `TALB`                              | `ALBUM`                                 | `©alb`                                   |
| track/disc number     | `TRCK`, `TPOS` (`n/total`)          | `TRACKNUMBER`, `TRACKTOTAL`, `DISCNUMBER`, `DISCTOTAL` | `trkn`, `disk`             |
| disc subtitle         | `TSST`                              | `DISCSUBTITLE`                          | `----:…:DISCSUBTITLE`                    |
| dates                 | `TDRC`/`TYER`, `TDOR`/`TORY`        | `DATE`, `ORIGINALDATE`                  | `©day`, `----:…:ORIGINALDATE`            |
| genres                | `TCON` (multi-value, `(nn)` refs)   | `GENRE` (repeatable)                    | `©gen`, `gnre`                           |
| composer              | `TCOM`                              | `COMPOSER`                              | `©wrt`                                   |
| compilation           | `TCMP`                              | `COMPILATION`                           | `cpil`                                   |
| sort names            | `TSOT`, `TSOP`, `TSO2`, `TSOA`      | `TITLESORT`, `ARTISTSORT`, `ALBUMARTISTSORT`, `ALBUMSORT` | `sonm`, `soar`, `soaa`, `soal` |
| MusicBrainz           | `UFID:http://musicbrainz.org`, `TXXX:MusicBrainz Album Id`, `…Release Group Id`, `…Artist Id`, `…Album Artist Id`, `…Release Track Id`, `…Album Type` | `MUSICBRAINZ_TRACKID`, `MUSICBRAINZ_ALBUMID`, `MUSICBRAINZ_RELEASEGROUPID`, `MUSICBRAINZ_ARTISTID`, `MUSICBRAINZ_ALBUMARTISTID`, `MUSICBRAINZ_RELEASETRACKID`, `RELEASETYPE` | `----:com.apple.iTunes:MusicBrainz …` |
| ReplayGain            | `TXXX:REPLAYGAIN_*`                 | `REPLAYGAIN_*`; Opus `R128_*_GAIN`      | `----:…:replaygain_*`                    |
| lyrics                | `USLT`, `SYLT`                      | `LYRICS`, `UNSYNCEDLYRICS` (LRC text detected as synced) | `©lyr`                  |
| label, ISRC, BPM, comment, explicit | `TPUB`, `TSRC`, `TBPM`, `COMM`, `TXXX:ITUNESADVISORY` | `LABEL`, `ISRC`, `BPM`, `COMMENT`, `ITUNESADVISORY` | `----:…:LABEL`, `----:…:ISRC`, `tmpo`, `©cmt`, `rtng` |

FLAC files are read through their Vorbis comment and `PICTURE` blocks; a FLAC file that also carries ID3v2 uses the Vorbis comment. APE tags and ID3v1 are read as fallbacks through `lofty`. WMA (ASF) is not parsed by `lofty`: such tracks index with file-name fallbacks (`tag_status = 'none'`) and play through transcoding.

**Text normalisation.** Values are trimmed, NUL-split (ID3v2.4 multi-value), stripped of control characters and capped at 1 KiB (lyrics 64 KiB, comment 2 KiB). `*_key` columns are NFKC, case-folded, whitespace-collapsed. Sort names come from sort tags, else from the name with a leading article from `ignored_articles` moved to the end.

**Multi-artist.** Artist entities are created only from explicit multi-value sources (multi-value frames, `ARTISTS`/`ALBUMARTISTS`, repeated `ARTIST`, several MusicBrainz artist ids); the single display credit (`TPE1` "A feat. B") stays as `credited_name` on position 0 when no multi-value source exists. Splitting free text on separators is off by default; an instance may set `artist_separators` (e.g. `[";", " / "]`). MusicBrainz artist ids pair with names by position when the counts match, otherwise they are ignored for that track. An artist is identified by MBID when known, else by `name_key`; a later track that supplies an MBID for a name-only artist upgrades that row in place.

**Album key.** In order: `mb:<MUSICBRAINZ_ALBUMID>`; else `tag:<album artist keys joined>|<album title key>` when an album artist is tagged or the track is a compilation (album artist "Various Artists"); else `dir:<folder_path>|<album title key>`. A track without an album tag gets `dir:<folder_path>|` and the folder name as album title. An album with a `dir:` key whose tracks all moved to another folder gets the new key and keeps its id and artwork, also when the album title tag of all its tracks changes; an album that has this key but only trashed tracks is merged into it. This keeps two different albums both titled "Greatest Hits" apart and joins multi-disc albums split into `CD1/`, `CD2/` only when they carry the same album artist or MBID.

**Album artists.** The tagged album artist(s); otherwise, for `dir:` albums, the single track artist when all tracks share it, else the synthetic `Various Artists` artist (`kind = 'various'`, one per household) and `compilation = true`.

**Compilations.** `compilation = true` when any track has `TCMP`/`COMPILATION`/`cpil` = 1, the MusicBrainz release type contains `compilation`, or the album artist key equals one of `various_artists_names` (default `["various artists", "various", "va"]`). Compilations list under `Various Artists` and under each track artist's "appears on" section.

**Missing values.** No title → file name without extension; no artist → the synthetic `Unknown Artist` (`kind = 'unknown'`).

**Artwork.** Candidates per album, best first: the front-cover picture (`APIC` type 3, FLAC `PICTURE` type 3, MP4 `covr`) of the lowest disc/track that has one; any other embedded picture; a folder image in the album's folder by priority `cover`, `folder`, `front`, `album`, `albumart` (case-insensitive, `.jpg`, `.jpeg`, `.png`, `.webp`). Artist artwork: a folder image named `artist.*` in the parent folder of the artist's album folders, else the artwork of the artist's most recent album. Embedded pictures are decoded once per distinct content hash: the original is stored with `Blobs::put` and referenced from the artwork's global ID with `Grant::Receipt` from the job scope (allowed by Files' group "Core: writes from job and event scopes", F3; hint `music/artwork/<id>/original.<ext>`); folder images are read in place through `ctx.content()` and not copied. The `music.artwork` job derives JPEG sizes 128, 300, 600 and 1200 px (longest edge, never upscaled, quality 85, EXIF orientation applied, metadata stripped) as derived blobs referenced from the artwork (brief decision 2). Images whose header declares more than 64 megapixels or that fail to decode are skipped (`error_code` `artwork-unreadable`), and the next candidate is used.

**Who sees a picture.** Albums and artists are grouped across the household, so the picture chosen for one can come from a folder that a caller who sees it cannot open. A folder image therefore goes only to who can view a track beside it: for a cover, a track of the album in the image's own folder (a cover in `CD1` belongs to `CD1`, as in the selection); for an `artist.*` image, a track by the artist in an album folder directly inside the image's folder. Decision: an embedded picture goes to whoever can view any track of an album that uses it. It travels with the song's tags, like the title and year the album already shares, and one stored picture can come from several copies. The original is never served: it can carry a location, and a folder image has its own permissions in Files. Each use is checked again (`no-cache`), as for files and streams, and an unchanged picture costs a 304 without reading it. Albums, artists and the album of a track name their picture as `artwork`, by the same rule: the embedded one if the album has it, also for somebody with a `cover.jpg` beside their own copy, so that an album looks the same for everyone; else among the images beside a track of the album they may see the household's choice, then the best name, then the folder path. An album without any names none, and an artist then names the newest cover among those the caller may see. An album with `cover_source` null or `kept` has only the household's picture to offer. The route and every read use this one rule, so no read names a picture that the route refuses.

**A cover for each folder.** The household's choice above is one picture per album, which somebody whose copy lies in another folder may not see. For an album without an embedded picture the job therefore keeps the best readable image of every folder in `album_covers` (migration 8), chosen by the same names and the same rule for upload links. A row names the image file and no place, because `folder_images` already follows a rename and a move, and goes with the album or the image. Identical images share one stored picture. When a folder cannot be read while another gave the album its picture, it keeps the row it has and the job runs again.

`albums.cover_source` says how the job chose: `embedded`, `folder`, or `kept` for an album it left as it was (mounted, waiting to be read, or unreadable now). It is null until the job has seen the album, as for every album after the update. `music.covers` asks one indexed question per household every 15 minutes, whether there is such an album, and queues the job only then. Every album the job goes through leaves that state, also one that it cannot read, so the check ends by itself.

**Files from an upload link.** Someone with an upload link may add files but not edit the folder, and a file name was enough to give an album or an artist another picture. Music therefore stores `link_id` on tracks and folder images (migration 0005) when `written_by` in Files' events (`files` D10) names a link.

- The *leading origin* of an album is "no link" once any live track has none, else its oldest link (link IDs are time-ordered). Only tracks of the leading origin give embedded pictures and the folders in which covers count (`origin::leading`).
- A folder image with a `link_id` counts only when it equals the leading origin. One without a link always counts, so the household can add a cover to a guest's album.
- An artist follows the same rule over the albums it has. Any live track without a link that credits the artist makes it the household's, so a guest's album gives no picture to an artist that the household knows only from a guest appearance.
- `album_plan` takes every album fact from the live tracks of the leading origin (from trashed ones only when no track is live), and `track_count` and `duration_ms` from all live tracks. The album key stays household-wide, so a guest's track joins an album in any folder: the owner allowed uploads, and the track is visible only to those who may see its file. `detail_in` names a disc after a track of the leading origin. The genre list counts an album under a genre of a visible track only when the album shows that genre.
- `ensure_artists` creates the artists of all credits before the albums, those of the household first and then those of each link from the oldest. The first credit names the artist. A credit from another origin with the same name and a new MusicBrainz ID uses that artist and leaves it as it is. A refresh compares a track's credits and an album's artists by artist ID and by the artist's name before and after it, so a repeated refresh publishes nothing.
- A track with new content keeps its old tags until the index job has read it again, so it stays in its album and still counts for the leading origin. While a track of that origin waits, the album and its artists keep their pictures. New content from another origin clears the tags, because the old ones say nothing about it. A track that was never read has no tags and belongs to no album yet.
- A restored track refreshes its album, as a trashed one does.
- `validate_album_snapshots` still compares all tracks, and both validations read the images through the same filter, so an image that does not count restarts no running refresh.
- Null means "through no link, or unknown". Mounts, files from before the change and sync have null, so nobody loses a cover. A repeated snapshot of a known version changes nothing.
- Everybody who uses one link is one origin. Stube cannot tell two guests with the same link apart; a link for each guest does.

### D7. Authorization

```rust
c.add(AuthzTypeDef::new("track")
    .relation("source", [S::type_("files/file")])
    .permission("view", ["source->view"]).visibility("view"));
c.add(AuthzTypeDef::new("album")
    .relation("track", [S::type_("music/track")])
    .permission("view", ["track->view"]).visibility("view"));
c.add(AuthzTypeDef::new("artist")
    .relation("track", [S::type_("music/track")])
    .permission("view", ["track->view"]).visibility("view"));
c.add(AuthzTypeDef::new("playlist")
    .relation("owner", [S::ACCOUNT]).relation("editor", S::SHAREES).relation("viewer", S::SHAREES)
    .permission("edit", ["owner", "editor"]).permission("view", ["viewer", "edit"])
    .permission("delete", ["owner"]).permission("share", ["owner", "household:manage"])
    .visibility("view").share_role("viewer", "view").share_role("editor", "edit"));
```

- A track is visible exactly when its source file is (`source->view`), so a file shared to one member, moved into a private folder or trashed changes music visibility with no music-specific state. Albums and artists are visible when at least one of their tracks is; their titles therefore never leak from private folders. Tuples: one per track (`source`), one per (album, track) and one per (artist, credited track), written by the subscriber and the index and refresh jobs through the job/event-scope write path (F3), audited with `actor_type = 'system'`. Because Files keeps `view` on trashed files, Music additionally excludes trashed tracks on every path (D5).
- Tracks, albums and artists are not shareable in Music; sharing the files is how a library is shared. Playlists are shareable through authorization's sharing endpoints (shares, groups, household audiences); share links to playlists are out of scope (`core/link` is not a playlist sharee).
- Every REST handler, MCP tool and Subsonic method checks before touching data: single objects through `Authz::access(p, required, obj)` (404 `not-found` when invisible, 403 `forbidden` when visible but the permission is missing); lists through the visible-track set below. Personal data (annotations, plays, queue) is keyed by `account_id = principal.account_id` and never readable by another account.
- **Visible-track set.** Each request calls `Authz::list_objects(p, "view", "music/track")`. When it returns `all_objects` (the common family case: the household's music is in shared folders), queries run unfiltered over the household. Otherwise the ids are paged into a per-request set and used to filter results. Music does not reuse visibility sets across requests: the SDK exposes no track-list revision, and the household ACL epoch intentionally does not change for structural Files moves. The core authorization service may cache listing candidates under its authoritative type and membership revisions. Album and artist lists are derived from visible tracks in SQL, not checked per row.
- **Playlists and hidden tracks.** A playlist's entries are filtered to tracks the caller can view; positions are renumbered in the response and no count of hidden entries is returned. Entry-wise edits (append, remove by entry id, move) work for editors regardless of hidden entries; a full replacement fails with 409 `urn:stube:problem:music:playlist-has-hidden-entries` when the playlist holds entries the caller cannot see, so an editor cannot silently delete them.
- **Aggregates are per caller.** Album and artist track counts, durations and genre lists, artist album counts and playlist entry counts in every response (REST, MCP, OpenSubsonic, resolver subtitles) are computed over the tracks the caller can view, never read from the stored `track_count`, `duration_ms`, `genres` or `entry_count` columns, which are household totals used only internally (ordering, the refresh job).
- **Object resolution.** Resolvers return `{title, subtitle, icon, mime, updated_at, deep_link, web_url}`: track (title; "artist · album"; `music-track`; the track's MIME; `/music/track/{id}`), album (title; album artists; `music-album`), artist (name; "n albums"; `music-artist`), playlist (name; "n tracks"; `music-playlist`). An album or artist resolves only when the caller may view at least one of its live tracks (or credits): Files keeps `view` on a trashed file, so a trashed track must not keep the summary alive, and a live track in a folder the caller cannot see must not either — otherwise the summary would tell a member that a live track remains in a library they cannot see. The shared icon set is generated from `design/icons/` and has no per-type music glyphs yet, so all four report `music` until the web UI group adds them (amended at implementation).

### D8. Streaming and transcoding

**Route.** `GET /api/music/v1/tracks/{id}/stream?format=&bitrate=&offset=&download=`, `RouteMeta { scope: Read, streaming: true, idempotency: None }`, also `HEAD`.

**Decision.** `format` ∈ `raw` (default), `mp3`, `opus`, `aac`. `bitrate` (kbps) is clamped to the profile's allowed set. The server serves the original when `format=raw`, or when `format` equals the source codec and the source bitrate is at most `bitrate`; otherwise it transcodes.

**Originals.** Served through `ctx.content().read` with the caller's scope and `ByteRange` from the `Range` header (single range; multi-range requests get the full representation, as RFC 9110 §14.2 allows). Responses: 200 with `Content-Length`, 206 with `Content-Range`, 416 `urn:stube:problem:blobs:range-not-satisfiable` with `Content-Range: bytes */<size>`; `Accept-Ranges: bytes`; strong `ETag` derived from `ContentMeta.etag` (`"c-<etag>"`); `If-None-Match` → 304, `If-Range` honoured; `Cache-Control: private, no-cache`; `Content-Type` = the track's MIME; `download=true` adds `Content-Disposition: attachment; filename*=UTF-8''<file name>` (RFC 6266).

**Profiles.**

| format | codec / container          | Content-Type | bitrates (kbps)                   | default |
| ------ | -------------------------- | ------------ | --------------------------------- | ------- |
| `mp3`  | `libmp3lame` CBR, MP3      | `audio/mpeg` | 96, 128, 160, 192, 256, 320       | 192     |
| `opus` | `libopus` VBR, Ogg         | `audio/ogg`  | 64, 96, 128, 160, 192, 256        | 128     |
| `aac`  | `aac` (native) LC, ADTS    | `audio/aac`  | 96, 128, 160, 192, 256            | 192     |

**ffmpeg invocation.** Built from a fixed template; the only variable parts are validated integers and an input demuxer name chosen from a fixed table:

```
ffmpeg -hide_banner -nostats -loglevel error -protocol_whitelist pipe,fd
       [-ss <offset>] -f <demuxer> -i pipe:0 | -i fd:3
       -map 0:a:0 -vn -sn -dn -map_metadata -1 -threads 1
       -c:a <codec> -b:a <bitrate>k -ar 48000|44100 -ac 2 -f <mp3|ogg|adts> pipe:1
```

**Input confinement** (security review of PR #25). ffmpeg never gets the `file` protocol, so no demuxer can open a secondary path (an HLS or concat playlist, a `file:` segment, a reference in a MOV `dref` atom); `pipe` and `fd` reach only the descriptors Music hands over. The input demuxer is pinned with `-f`: the index job records the container `lofty` identified (`mp3`, `flac`, `ogg`, `mov` for MP4/M4A, `wav`, `aiff`, `ape`, `wv`, `asf`), and only that table maps to demuxer names; a track whose container is unknown or not in the table is never transcoded (`format` requests get the original, or 503 `transcoding-unavailable` when the original is not playable either), so probing never runs and playlist demuxers (`hls`, `concat`, `ffconcat`, `image2`, `tee`) are unreachable. If the bytes do not match the pinned demuxer, ffmpeg exits non-zero and the request ends without a body change. The source streams into stdin from `ctx.content().read`. When `seekable_input_required` is set (MP4 with `moov` after `mdat`), the source is first copied into the scratch directory (`src/<key>`, evicted with the cache), opened by Music, and passed to the child only as inherited descriptor 3 (`-i fd:3`), never as a path. On Linux the child additionally runs under a Landlock ruleset applied between `fork` and `exec` that allows only read and execute on the ffmpeg binary and the system library directories (`/usr`, `/lib`, `/lib64`, `/etc/ld.so.cache`) and no access to the data directory, the scratch directory, blob storage or external mounts; when the kernel lacks Landlock, Music logs a warning once and relies on the protocol and demuxer pinning. The child gets an empty environment, an empty directory as working directory, `kill_on_drop`, and is killed when the client disconnects or after `transcode_timeout` (default 30 min). `-ss` before `-i` makes the offset a decoder-side skip (OpenSubsonic `transcodeOffset`).

**Live response.** 200, `Transfer-Encoding: chunked`, `Accept-Ranges: none`, no `ETag`; a `Range` header is ignored. Clients seek in transcoded streams by requesting a new `offset`. Subsonic requests with `estimateContentLength=true` get `Content-Length = ceil(duration_s × bitrate / 8)` and the body is padded or truncated to exactly that length (padding with the codec's silence frames is not attempted; the stream ends early and clients treat the short read as end of track, which is how other servers behave).

**Cache.** A transcode with `offset = 0` is teed into `<scratch>/transcodes/<household>/<key>.part`, where `key = BLAKE3(file_id ‖ content etag ‖ profile ‖ bitrate ‖ profile_version)`, and renamed to `<key>.<ext>` when ffmpeg exits 0; a failed or aborted run deletes the part file. A cached entry is served like an original (200/206/416, `Content-Length`, strong `ETag "t-<key>"`). Two concurrent requests for the same key: the second waits up to 2 s for the first to finish its header, then streams from the growing part file (tail-follow), so a popular track is transcoded once. Eviction is LRU by last access to stay under `transcode_cache_bytes` (default 2 GiB, at most the module's scratch quota); entries are per household, never shared across households, and the whole directory is wiped on restart by the scratch provider.

**Limits.** At most `max_concurrent_transcodes` ffmpeg processes per instance (default: half the CPUs, at least 1) and 2 per account; a request beyond either gets 503 `urn:stube:problem:music:transcoder-busy` with `Retry-After: 5`. With no usable ffmpeg (probed with `ffmpeg -version` at start; the version is logged and exported as `stube_music_ffmpeg_info`), `GET /formats` lists only `raw` and any request that needs transcoding gets 503 `urn:stube:problem:music:transcoding-unavailable`; Subsonic `stream` falls back to the original instead (D9).

**Plays.** Streaming never records a play (OpenSubsonic rule); plays come from `POST /plays` or Subsonic `scrobble`.

### D9. OpenSubsonic

Spec followed: the OpenSubsonic API, <https://opensubsonic.github.io/> (formerly opensubsonic.netlify.app, which now redirects), source repository <https://github.com/opensubsonic/open-subsonic-api>, read at commit `dfbfccf` (2026-11-13); OpenSubsonic version 1. Pages used: `/docs/api-reference/`, `/docs/responses/subsonic-response/`, `/docs/responses/error/`, `/docs/opensubsonic-changes/`, `/docs/extensions/` and the endpoint pages under `/docs/endpoints/`.

**Mount.** `ProtocolSpec` at `/dav/music/rest/{method}` (clients use `https://host/dav/music` as server URL, brief decision 8), also accepting the legacy `{method}.view` suffix, GET and POST (`formPost` extension: parameters from the query string and an `application/x-www-form-urlencoded` body, merged, body wins). `RouteMeta { streaming: true, idempotency: None, error_format: Raw, auth: Delegated, body_limit: 64 KiB }`.

**Envelope.** `subsonic-response` with `status`, `version = "1.16.1"`, `type = "stube"`, `serverVersion = <crate version>`, `openSubsonic = true`, and `error {code, message, helpUrl?}` on failure. `f=xml` (default, `text/xml; charset=utf-8`, namespace `http://subsonic.org/restapi`), `f=json`, `f=jsonp` (`callback` validated as a JavaScript identifier, else error 10). Errors use HTTP 200, as the Subsonic convention and the spec's examples imply; binary endpoints (`stream`, `download`, `getCoverArt`) return the error envelope as XML with `text/xml`. Methods not in the set below return error 0 "not implemented" with HTTP 404, matching the spec's work-in-progress OpenAPI description. All OpenSubsonic object fields Stube supports are always present (empty or default when there is no data), as the spec requires.

**Authentication** (decision on brief decision 8). Accepted:

1. `apiKey=<app password>`: the `apiKeyAuthentication` extension. The key is a Stube app password (`stube_app_…`, server-generated, 256 random bits, viewable and revocable in Settings and through `/api/v1/me/app-passwords`, as the extension requires). Sending `u` together with `apiKey` gives error 43; an unknown or revoked key gives 44; `tokenInfo` returns the account username.
2. `u=<username>&p=<app password>` or `p=enc:<hex>`: plain password over TLS. Only app passwords are accepted, never the account password, so a leaked Subsonic configuration exposes one revocable, music-scoped credential.
3. `t`/`s` salted token: **not supported**; answered with error 41 and `helpUrl` pointing at the Stube docs page that explains creating an app password and choosing "plain"/"API key" authentication in the client. Supporting it needs the server to hold a recoverable secret: identity stores only SHA-256 hashes of app passwords; sealing a second, plaintext-recoverable copy per app password would put every Subsonic credential one master-key-plus-database compromise away from disclosure, and the protocol then compares `md5(secret ‖ salt)`, which offers nothing over a plain password inside TLS. The spec itself calls MD5 "obsolete and broken", recommends that servers with API keys drop token auth, and requires error 41 in that case; clients retry with another method on 41.
4. Several credential sets at once: error 43. No credentials: error 10. Wrong credentials: error 40. Missing scope: error 50.

`getOpenSubsonicExtensions` and `ping` without credentials: the former answers (the spec requires it without authentication), `ping` requires credentials. Authentication runs through the gateway's delegated protocol authentication (Amendment A1), which applies the same app-password verification, failure throttling, household binding (active household, membership, module enabled) and principal rate limits as Basic authentication, and returns a `Principal` or a problem that the module renders as a Subsonic error (401 → 40/44, 403 scope → 50, 404 module disabled → 40, 429 → 0 with message "rate limited" and HTTP 429). Required scopes: `music:read` for reads, `music:write` for `star`, `unstar`, `setRating`, `scrobble`, playlist mutations, `savePlayQueue*`, `startScan`.

**Extensions advertised:** `apiKeyAuthentication` [1], `formPost` [1], `songLyrics` [1], `transcodeOffset` [1], `indexBasedQueue` [1].

**Endpoint set (MVP).**

| category        | methods                                                                                                                                                                                                                   | notes                                                                                                                                         |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| system          | `ping`, `getLicense`, `getOpenSubsonicExtensions`, `tokenInfo`                                                                                                                                                            | license always valid                                                                                                                          |
| browsing        | `getMusicFolders`, `getIndexes`, `getMusicDirectory`, `getGenres`, `getArtists`, `getArtist`, `getAlbum`, `getSong`, `getArtistInfo`, `getArtistInfo2`, `getAlbumInfo`, `getAlbumInfo2`, `getTopSongs`, `getSimilarSongs`, `getSimilarSongs2` | one music folder (id `1`, "Music"); directories are the artist → album → track hierarchy; info calls return artwork URLs and empty text; `getTopSongs` ranks the artist's tracks by household play count; similar lists are empty |
| lists           | `getAlbumList`, `getAlbumList2` (all ten types), `getRandomSongs`, `getSongsByGenre`, `getNowPlaying`, `getStarred`, `getStarred2`                                                                                        | `frequent`/`recent` use the caller's plays; `highest` the caller's ratings; `size` ≤ 500                                                      |
| searching       | `search2`, `search3`                                                                                                                                                                                                      | substring match on title, artist and album keys; empty `query` lists everything (clients use it to sync)                                      |
| playlists       | `getPlaylists`, `getPlaylist`, `createPlaylist`, `updatePlaylist`, `deletePlaylist`                                                                                                                                       | `public` maps to sharing with the household audience `everyone`; `songIndexToRemove` indexes the visible entries                              |
| media retrieval | `stream`, `download`, `getCoverArt`, `getLyrics`, `getLyricsBySongId`                                                                                                                                                     | `maxBitRate`, `format` (`raw`, `mp3`, `opus`, `aac`), `timeOffset`, `estimateContentLength`; `getCoverArt` takes artwork ids only, `size` picks the nearest derived size ≥ requested |
| annotation      | `star`, `unstar`, `setRating`, `scrobble`                                                                                                                                                                                 | `scrobble submission=false` updates now-playing only                                                                                          |
| bookmarks/queue | `getPlayQueue`, `savePlayQueue`, `getPlayQueueByIndex`, `savePlayQueueByIndex`, `getBookmarks`                                                                                                                            | the same saved queue as the web player; `getBookmarks` returns an empty list                                                                  |
| scanning        | `getScanStatus`, `startScan`                                                                                                                                                                                              | `startScan` needs household `manage`, else 50                                                                                                 |
| user            | `getUser`                                                                                                                                                                                                                 | own account only; roles from scopes (`streamRole`, `downloadRole`, `playlistRole`, `coverArtRole`, `commentRole` false, `adminRole` false)    |

Not implemented (error 0, HTTP 404): `search`, `getVideos`, `getVideoInfo`, `hls`, `getCaptions`, `getAvatar`, sharing, podcasts, jukebox, internet radio, chat, user management other than `getUser`, `createBookmark`/`deleteBookmark`, and the `transcoding`, `playbackReport`, `sonicSimilarity`, `getPodcastEpisode` and `topSongsByArtistId` extension endpoints.

**Ids.** Subsonic ids are the bare UUIDs of Stube objects (the endpoint implies the type); cover-art ids are artwork UUIDs. `getIndexes` groups artists by the first letter of the sort name after `ignored_articles`.

**Format choice in `stream`.** No `format` and no `maxBitRate` (or source bitrate ≤ `maxBitRate`): original. Otherwise transcode to `format`, or to the account's `stream_format` setting, or to `mp3` (the format every Subsonic client plays). When transcoding is unavailable or busy, Subsonic `stream` serves the original rather than failing, because Subsonic clients cannot retry with another format.

**Writes and idempotency.** Protocol routes carry no `Idempotency-Key` (api-gateway enforces `None`). `scrobble` is naturally idempotent (unique `(account, track, played_at)`); `star`, `unstar`, `setRating`, `savePlayQueue*` are full-state sets; `createPlaylist` retried by a client may create a duplicate, as with every Subsonic server.

### D10. REST API (`/api/music/v1`)

| method and path                                   | permission / scope                                   | idempotency | notes                                                                                                  |
| ------------------------------------------------- | ---------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------ |
| `GET /tracks`                                     | visible tracks, `music:read`                         | —           | filters `album`, `artist`, `genre`, `file` (a `stube:files:file:` id), `starred`, `q`; sort `title`, `artist`, `album`, `added`, `played`, `random` (seeded); sealed cursor |
| `GET /tracks/{id}`                                | `view`                                               | —           | full metadata, artists, album, artwork, caller's star/rating/play count                               |
| `GET`/`HEAD /tracks/{id}/stream`                  | `view`                                               | —           | D8, streaming                                                                                          |
| `GET /tracks/{id}/lyrics`                         | `view`                                               | —           | `{synced: [{start_ms, text}]?, unsynced?, lang?}`                                                      |
| `GET /albums`, `GET /albums/{id}`                 | visible / `view`                                     | —           | sort `title`, `artist`, `year`, `added`, `played`, `frequent`, `starred`, `random`; filters `artist`, `genre`, `year_from`, `year_to`, `compilation`, `q` |
| `GET /artists`, `GET /artists/{id}`               | visible / `view`                                     | —           | artist detail lists albums and "appears on"                                                            |
| `GET /genres`                                     | visible                                              | —           | name, track count, album count                                                                         |
| `GET /artwork/{id}?size=`                         | `view` on a track of an album that uses it (D6)      | —           | derived sizes only, `ETag`, `Cache-Control: private, no-cache`                                        |
| `GET /formats`                                    | `music:read`                                         | —           | available profiles and bitrates                                                                        |
| `GET /playlists`, `POST /playlists`               | visible / any member, `music:write`                  | Replay      | create sets `owner`                                                                                    |
| `GET /playlists/{id}`, `PATCH /playlists/{id}`, `DELETE /playlists/{id}` | `view` / `edit` / `delete`    | Replay      | `ETag` = revision; `If-Match` honoured on `PATCH` and `DELETE`                                         |
| `POST /playlists/{id}/entries`                    | `edit`                                               | Replay      | append or insert `{tracks: [id], position?}`                                                           |
| `PUT /playlists/{id}/entries`                     | `edit`                                               | Replay      | replace; `If-Match` required, missing or stale → 412 `precondition-failed`; 409 when hidden entries      |
| `POST /playlists/{id}/entries/remove`             | `edit`                                               | Replay      | `{entries: [entry_id]}`                                                                                |
| `POST /playlists/{id}/entries/move`               | `edit`                                               | Replay      | `{entry, position}`                                                                                    |
| `GET /favourites`                                 | own, `music:read`                                    | —           | starred tracks, albums, artists                                                                        |
| `PUT`/`DELETE /favourites/{object}`               | `view` on object, `music:write`                      | Replay      | object = global id of a track, album or artist                                                         |
| `PUT /ratings/{object}`                           | `view`, `music:write`                                | Replay      | `{rating: 0..5}`, 0 clears                                                                             |
| `GET /plays`, `POST /plays`, `DELETE /plays`      | own; `POST` needs `view` on the track                | Replay      | `POST {track, played_at?, submission}`; `submission=false` only updates now-playing                    |
| `GET /now-playing`                                | own plus members who share it and whose track the caller can view | —  | D17                                                                                                    |
| `GET /queue`, `PUT /queue`                        | own                                                  | Replay      | `PUT` full state; `If-Match` optional                                                                  |
| `GET /library`                                    | `music:read`                                         | —           | counts of visible tracks/albums/artists, household pending/failed counts with error codes, last index time |
| `POST /library/rescan`                            | `core/household#manage`, `music:write`               | Replay      | `202 {job}`                                                                                            |

List responses use the gateway's `Page<T>` with sealed cursors (R30). Item shapes: track `{id, title, artists[{id, name}], album{id, title, artwork}, album_artists, disc, track, duration_ms, year, genres, codec, bitrate_kbps, sample_rate, bit_depth, channels, size, mime, file, starred_at, rating, play_count, last_played_at, mbid, replay_gain, revision}`; global ids in REST bodies are full `stube:music:…` strings.

**Atomic replay response policy.** The additive public SDK helpers `StoredResponse::from_response` and `StoredResponse::for_replay` share one allowlist: `Content-Type`, `Location` and `ETag`. Gateway capture uses `from_response`, which keeps only the first value of each header when it is visible ASCII; transactional `IdempotencyCompletion::{complete, complete_after_response}` uses `for_replay`. Both reject invalid HTTP status codes and 5xx responses. A rejected response is not stored, and transactional completion does not mark its handle complete. Gateway replay converts status with `StatusCode::from_u16`, so persisted responses follow the same status validity rule.

Music rescan uses the additive `IdempotencyMode::ReplayAuthorized` route mode. On a completed retry, the gateway invokes this route's handler with the stored response; Music repeats its existing household `manage` check, commits the read transaction, and only then returns the stored body. The gateway adds `Idempotency-Replayed` only when the handler returns that stored response. A denied retry therefore returns the ordinary RFC 9457 `forbidden` problem, with no job reference or replay marker. Other route modes keep their existing replay behavior. This additive route contract advances `MODULE_CONTRACT_VERSION` from `1.6.0` to `1.7.0`; WIT package versions follow the SDK, with no WIT interface shape change.

This policy serves a cross-cutting need: mutations and their replay responses commit atomically. Music rescan and core household module/job administration use this path (`server/crates/stube/src/household_jobs.rs`). The SDK module contract advances additively from `1.5.0` to `1.6.0`. Modules declaring `^1` or `^1.5` remain compatible. Code that requires the helpers can declare `^1.6`. `Module` and `ModuleCtx` do not change, so the WIT interface mapping stays the same. The WIT package version continues to follow `MODULE_CONTRACT_VERSION`.

### D11. MCP tools

All `ToolSpec`s use the same service functions as REST and have a `ParityCase`:

| tool                                                                       | REST counterpart                              | annotations                                         |
| -------------------------------------------------------------------------- | --------------------------------------------- | --------------------------------------------------- |
| `music_list_tracks`, `music_get_track`, `music_get_lyrics`                 | `GET /tracks`, `/tracks/{id}`, `…/lyrics`     | read-only                                           |
| `music_list_albums`, `music_get_album`, `music_list_artists`, `music_get_artist`, `music_list_genres` | corresponding `GET`s | read-only                                         |
| `music_list_playlists`, `music_get_playlist`                               | `GET /playlists`, `/playlists/{id}`           | read-only                                           |
| `music_create_playlist`, `music_update_playlist`                           | `POST /playlists`, `PATCH /playlists/{id}`    | write                                               |
| `music_add_playlist_entries`, `music_move_playlist_entry`                  | `POST …/entries`, `…/entries/move`            | write, idempotent false                             |
| `music_remove_playlist_entries`, `music_set_playlist_entries`, `music_delete_playlist` | `…/entries/remove`, `PUT …/entries`, `DELETE /playlists/{id}` | destructive, `exposure: DeletesData` (confirmation) |
| `music_list_favourites`, `music_set_favourite`, `music_unset_favourite`, `music_set_rating` | favourites and ratings routes | read-only / write, idempotent                    |
| `music_list_plays`, `music_get_now_playing`                                | `GET /plays`, `GET /now-playing`              | read-only                                           |
| `music_clear_plays`                                                        | `DELETE /plays`                               | destructive, `DeletesData`                          |
| `music_get_queue`, `music_set_queue`                                       | `GET`/`PUT /queue`                            | read-only / write, idempotent                       |
| `music_library_status`, `music_list_formats`                               | `GET /library`, `GET /formats`                | read-only                                           |
| `music_rescan_library`                                                     | `POST /library/rescan`                        | write, idempotent                                   |

REST-only, with a documented parity exemption: `GET /tracks/{id}/stream` and `GET /artwork/{id}` (binary media; an agent gets the track's metadata and its web deep link instead) and `POST /plays` with `submission` (a play is a client playback event; an agent does not listen). A `ParityExemption` contribution names a tool, so it cannot name a route without one; the reason is written in the route's module documentation instead. `ResourceSpec`s `music/track`, `music/album`, `music/artist`, `music/playlist` (`application/json`, not listable) return the same JSON as the `GET` routes. Output trust is `UserControlled` (tags are user data). Tool and resource visibility follow mcp-host: hidden when the module is off for the household.

### D12. Search

`SearchSource`s for the four types, permission `view`, no embedding spaces. Documents:

| type     | title         | body                                                              | facets                                             |
| -------- | ------------- | ----------------------------------------------------------------- | -------------------------------------------------- |
| track    | title         | artists, album, album artists, composer, genres, year, comment    | `kind=track`, `genre`, `year`, `artist`            |
| album    | title         | album artists, year                                               | `kind=album`, `year`, `artist`                     |
| artist   | name          | sort name                                                         | `kind=artist`                                      |
| playlist | name          | comment                                                           | `kind=playlist`                                    |

A document holds only fields that anyone with `view` on that object may read (security review of PR #25). Album and artist `view` is granted by any single track and playlist `view` by a share role, while their children may be hidden from the same caller, so no child title (track, album, or a file-name fallback) is copied into a parent's document and search snippets cannot quote it. A track is found through its own document, which carries its album and artist names.

Album `record_labels` aggregate per-file tags, so they are omitted from the album search document. An album viewer may not view every sibling track, and labels must not become searchable or appear in snippets through the shared album document.

`revision` = the row's `revision`. Documents are submitted in the transaction that changes the row; removals in the deleting transaction. `DocumentSource` pages each table by `(id)` for reindex. Results render through the resolvers (D7), so the global search window opens Music at the right object.

### D13. Events

**Emitted** (`EventType`, `client_visible: true`, `read_permission: "view"`), committed in the changing transaction with `subject_version = revision`:

- `dev.stube.music.track.created|updated|trashed|deleted`: data `{album, artists: [gid], file}`.
- `dev.stube.music.album.created|updated|deleted`: data `{artists: [gid]}` (album artists only).
- `dev.stube.music.artist.created|updated|deleted`: data `{}`.
- `dev.stube.music.playlist.created|updated|deleted`: data `{owner}`.

Data carries ids, never titles or counts: events are gated by `view` on the subject, and a stored count (playlist entries, album tracks) includes children the recipient may not be able to view, so it would reveal how many hidden entries exist (security review of PR #25). Titles and counts reach clients only through reads that compute them for the caller. Annotations, plays and the queue emit nothing (they are private and change at playback rate).

**Consumed:** `dev.stube.files.file.created|updated|moved|trashed|restored|deleted` and `dev.stube.files.file.snapshot` (`music.files`, backfill), `dev.stube.files.folder.moved|updated` (`music.files-live`; `updated` only when `changed` contains `name` or `path`), `dev.stube.core.membership.removed` (`music.membership`: deletes the departed account's annotations, plays and queue in that household, and transfers ownership of its playlists to the household owner, the `owner` membership with the earliest `created_at`, as blob-storage does for charges). `dev.stube.core.module.enabled` and `module.purged` are handled by the backfill machinery (jobs-and-events D12), which re-delivers snapshots.

### D14. Portability, export and purge

**On disk.** Music writes no user data to disk: audio stays in Files; artwork originals and derived sizes are blobs under the household prefix with hints `music/artwork/<artwork id>/{original,128,300,600,1200}.<ext>`, so the blob manifest names them; the transcode cache lives in scratch and is discarded on restart. The library metadata is derived from tags and is rebuildable by re-enabling the module.

**Exporter** (`Exporter::formats`: `{name: "m3u8", standard: "Extended M3U (de-facto; UTF-8 .m3u8)", ext: "m3u8"}`, `{name: "json", standard: "RFC 8259", ext: "json"}`, `{name: "listenbrainz-jsonl", standard: "ListenBrainz JSON listen format", ext: "jsonl"}`):

- `music/playlists/<sanitised name>-<id8>.m3u8`: `#EXTM3U`, then per visible entry `#EXTINF:<seconds>,<artist> - <title>` and the path of the track's file relative to the playlist file inside the archive, `../../files/<space dir>/<path>`, matching the Files exporter's `files/<space dir>/<path>` layout, where `<space dir>` is the shared space's name or `home-<username>` (Files D19, reconciliation F33). Music takes `<space dir>` and `<path>` for each file id from Files' `files/index.json` rules through object resolution of the space (N6). Files does not export external content; entries for external files keep the same path form and resolve when the mount directory is copied into that place.
- `music/favourites.json`: `{tracks|albums|artists: [{id, title, artists, starred_at, rating}]}` for the exporting account.
- `music/listens.jsonl`: one ListenBrainz-style listen per line (`listened_at`, `track_metadata {artist_name, track_name, release_name, additional_info {duration_ms, recording_mbid, release_mbid}}`) for the exporting account.
- Account export: playlists the account owns, its favourites and its listens. Household export: every playlist in the household plus the requesting owner's own favourites and listens; other members' listening history is personal and leaves only through their own account export.

**Purge.** The `PurgeHook` runs the default table purge (all `m_music` tables in reverse foreign-key order) and deletes `<scratch>/transcodes/<household>/`. Blob references, authz tuples and search documents are purged by their owners' `module.purged` subscribers. Household deletion follows the core's household purge for module data.

### D15. Web UI

Built against the client-architecture module contract (brief decision 4): the bundle exports `mount(el, ctx) -> { unmount() }`, uses only `ModuleContext` (api fetch with the BFF session cookie, navigate, theme tokens, window id/title, open object, drag-and-drop, background surfaces) and imports neither the shell nor another module.

**Surfaces.**

- `ClientSurface`: nav `{name: "Music", icon: "music"}`; routes `/music`, `/music/albums`, `/music/artists`, `/music/tracks`, `/music/genres`, `/music/playlists`, `/music/favourites`, `/music/history`, `/music/album/{id}`, `/music/artist/{id}`, `/music/playlist/{id}`, `/music/track/{id}`, `/music/queue`, `/music/play/file/{id}`; `open_with` `audio/*` → `/music/play/file/{id}`.
- **Window** (one or more): library views (albums grid with artwork; artists list grouped by initial; virtualised tracks table with sortable columns; genres; playlists; favourites; history), detail pages, a module-local filter box (`q`), and the queue view.
- **Background surface `player`**: declared in the bundle's `BackgroundDecl` with `autostart` (reconciliation F22), so the shell starts it at load when the module is enabled for the household and a saved queue exists, without a Music window. It owns the single `HTMLAudioElement`, the queue state and the Media Session (`navigator.mediaSession`: metadata with artwork, play/pause/next/previous/seek handlers). It renders the mini-player into the shell's mini-player host: artwork, title, artist, play/pause, previous, next, seek bar with elapsed/remaining time, volume, shuffle, repeat (off/all/one), a queue popover, and a button that opens or focuses a Music window at the current track. It keeps playing when every Music window is closed and while other apps' windows are used; it stops only on sign-out, household switch, pause, or module disable.

**Interim: the player is part of the window.** Background surfaces (client-architecture group 25) are not built, so until they are, each Music window holds one audio element and an in-memory queue, with the browser's media controls for play, pause, seek and volume, and previous and next. It plays the original (transcoding is group 15). Playback continues while other windows are in front or Music is minimised, and stops when the window closes or the page reloads. Tasks 27.1 and 27.2 stay open.

**Player behaviour.**

- Format: `raw` when `audio.canPlayType(track.mime)` is `"probably"` or `"maybe"` and `max_bitrate_kbps` allows; else the account's `stream_format`, else `opus` when playable, else `aac` when playable (Safari), else `mp3`. A transcoded track seeks by reloading with `offset`.
- Errors: `transcoder-busy` retries after `Retry-After`; `source-unavailable` and `not-found` skip to the next track with a toast; problem `title`/`detail` are shown, keyed by `type`.
- Plays: a play is submitted after half the duration or 4 minutes, whichever first (the Last.fm/ListenBrainz rule), with `submission=false` at start for now-playing.
- Queue: play now, play next, add to queue, reorder by drag or keyboard (Alt+↑/↓), remove, clear, shuffle (keeps the current track first), repeat. The queue is saved with `PUT /queue` 2 s after the last change, on pause and on page hide, and restored on load (also from a Subsonic client's `savePlayQueue`), without autoplay.
- Tabs: a `BroadcastChannel` per account; when playback starts in one tab, the others pause.
- Drag and drop: tracks, albums, artists and playlists are draggable as `application/x-stube-object` global ids; the queue, the mini-player and playlist views accept them (albums and artists expand to their tracks in order). Audio files dragged from a Files window (`stube:files:file:…`) are resolved with `GET /tracks?file=` and queued; non-audio objects are refused with a visible hint.
- Live updates: the window listens to the shell-provided client event stream for `dev.stube.music.*` and refetches the affected view; deleted tracks in the queue are skipped when reached.
- Mobile collapse: one full-screen app at a time; the mini-player docks above the shell's bottom navigation and stays visible in every app.
- Accessibility: every control has a label; Space toggles play when the mini-player has focus; lists support arrow keys, Enter (play), and context menus by keyboard; track changes are announced through a polite live region. All visual values come from design tokens (roles `surface`, `on-surface`, `primary`, `outline`, `elevation-2`; components `IconButton`, `Slider`, `List`, `Grid`, `Menu`, `Toast`).

### D16. Scratch capability provider (core)

```rust
// stube-sdk::scratch
pub trait Scratch: Send + Sync {
    fn dir(&self) -> &std::path::Path;                                 // <scratch_dir>/<module>, mode 0700
    fn create<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<ScratchFile, ScratchError>>;  // rel: [A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*, ≤ 255 B, no ".."
    fn remove<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<(), ScratchError>>;           // file or directory
    fn usage(&self) -> ScratchUsage;                                   // { used, quota }
}
pub struct ScratchFile { /* tokio::fs::File + path; writes are counted against the quota */ }
pub enum ScratchError { InvalidPath, QuotaExceeded { quota: u64 }, Io(std::io::Error) }
```

- `ModuleCtx::scratch()` returns `Result<&dyn Scratch, CapabilityError>` and fails unless the manifest declares `scratch`. The provider is registered by `stube` so `Capability::Scratch` gains a provider and modules declaring it can start (core-foundation D2).
- Config `[scratch]`: `dir` (default `<data_dir>/scratch`), `default_quota` (default 2 GiB), `quotas` (`{ music = "8GiB" }`). Unknown module ids in `quotas` fail startup.
- At startup the provider deletes and recreates `<dir>/<module>` for every module that declares `scratch` (mode 0700, owned by the process user), refusing to start if `dir` is a symlink or not writable. Paths are resolved relative to the module directory only; `rel` is validated syntactically and opened with `O_NOFOLLOW` per component, so a module cannot escape its directory.
- The quota counts bytes written through `ScratchFile` and existing file sizes found by `usage()`; a write that would exceed it fails with `QuotaExceeded`, which callers handle (Music evicts its cache). Scratch is per module and per instance; household separation inside it is the module's job (Music uses `transcodes/<household>/`).
- Contract version: additive (new service trait and accessor), "the next minor" of `MODULE_CONTRACT_VERSION` in landing order (reconciliation F25; Files' `Content` may take 1.1.0 first, in which case `Scratch` is 1.2.0). WIT: a `scratch` host import with `create: func(rel: string) -> result<output-stream, scratch-error>`, `open: func(rel: string) -> result<input-stream, scratch-error>`, `remove`, `usage`; a WASM guest could alternatively receive the directory as a `wasi:filesystem` preopen.
- Data portability: scratch contents are temporary by definition; nothing in it is exported, backed up or recovered.

### D17. Configuration and settings

```toml
[modules.music]
enabled = true
ffmpeg_path = "ffmpeg"                 # looked up on PATH; distribution ships a pinned build
max_concurrent_transcodes = 0          # 0 = half the CPUs, at least 1
per_account_transcodes = 2
transcode_timeout = "30m"
transcode_cache_bytes = "2GiB"         # ≤ the module's scratch quota
artist_separators = []                 # e.g. [";", " / "]
various_artists_names = ["various artists", "various", "va"]
ignored_articles = ["The", "A", "An"]
```

Account settings (`SettingsSchema`, per household and account): `stream_format` (`auto` | `raw` | `opus` | `aac` | `mp3`, default `auto`), `max_bitrate_kbps` (0 = unlimited, else one of the profile bitrates; default 0), `share_now_playing` (default `false`; when true, other members who can view the track see it in now-playing lists). No household settings in the MVP.

### D18. Problem types

| type                                                     | status | when                                                                                             |
| -------------------------------------------------------- | ------ | ------------------------------------------------------------------------------------------------ |
| `urn:stube:problem:music:transcoder-busy`                | 503    | instance or per-account transcode limit reached; `Retry-After: 5`                                |
| `urn:stube:problem:music:transcoding-unavailable`        | 503    | the request needs a transcode and no usable ffmpeg is configured                                 |
| `urn:stube:problem:music:source-unavailable`             | 503    | the external mount is offline or the file vanished underneath; `Retry-After: 30`                 |
| `urn:stube:problem:music:playlist-has-hidden-entries`    | 409    | full replacement of a playlist that contains entries the caller cannot view                      |
| `urn:stube:problem:blobs:range-not-satisfiable`          | 416    | from blob-storage, also used for external sources and cached transcodes                          |
| core: `validation` 400, `unauthenticated` 401, `forbidden` 403, `household-required` 403, `not-found` 404, `conflict` 409, `precondition-failed` 412, `idempotency-key-reused` 422, `rate-limited` 429, `internal` 500 | | as registered by core-foundation |

Subsonic responses map problems to Subsonic codes (D9) and never emit problem documents.

## WIT note

The `Module` trait and `ModuleCtx` keep their shape; the only SDK change is the additive `Scratch` service (D16) with its WIT import. Everything Music contributes is plain data (`RouteSpec`, `ProtocolSpec`, `AuthzTypeDef`, `ToolSpec`, …), so a WASM build of Music would map onto the existing interfaces, with two gaps that do not affect the native first-party crate: tag parsing and image resizing compile to WASM as pure Rust, but spawning `ffmpeg` has no WASI equivalent; a WASM Music would need a future `media.transcode` host import (stream in, stream out, fixed profile ids), which this change does not define.

## Cross-change needs

| id | what                                                                                                                                                                                                                                       | from                         |
| -- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------- |
| N1 | File events and snapshot records as Files D10 specifies (`subject_version`, data `{id, space, parent, name, path, media_type, size, content_version, live, changed}`), including `trashed` and `restored` | files (MET) |
| N2 | Folder event data `{id, space, parent, name, path, old_path, old_parent}` (reconciliation F9), with `old_path` also on a renaming `folder.updated` | files |
| N3 | `ctx.content().read` for `files/file` with the `content_reads` manifest declaration (F13, F21) and `files:mount-unavailable` for offline mounts | files groups 1–2 |
| N4 | `Authz::write`/`remove_object` and `Blobs::reference` with `Grant::Receipt` from job and event scopes, for the module's own types (F3) | files group "Core: writes from job and event scopes" |
| N5 | `files/file` declares a `view` permission (the `source->view` arrow)                                                                                                                                                                        | files                        |
| N6 | The Files exporter's `files/<space dir>/<path>` layout and a way to name a space's export directory (resolver title of the space or `files/index.json`) | files                        |
| N7 | Delegated protocol authentication for credentials in query/form parameters (amendment A1) and key-only app-password verification (amendment A4)                                                                                            | api-gateway, identity        |
| N8 | Module UI contract: `mount(el, ctx)`, `ModuleContext` with api fetch, navigate, theme tokens, window title, open object, `application/x-stube-object` drag and drop, the client event stream, and **background surfaces**: a module-registered component that lives outside any window for the shell session, renders into the shell's mini-player host (desktop: shell chrome; mobile collapse: docked above bottom navigation), can open/focus the module's window, and is torn down on sign-out or household switch | client-architecture          |
| N9 | General app: hosting the Music bundle and its background surface; background audio when the app is backgrounded (a bridge to native audio session/MediaSession) or an explicit statement that playback stops when backgrounded | mobile-apps                  |
| N10 | (Music task 14.3 writes the line into `deploy/image/runtime-packages.txt`, F16.) A pinned `ffmpeg` build (with `libmp3lame`, `libopus`, native `aac`; no non-free components) in the server image on `PATH`, and the `scratch` directory on a local volume sized for the transcode cache | distribution                 |
| N11 | The Settings system app renders `SettingsSchema` (Music account settings) and the app-password page shows a "Subsonic / music apps" hint (server URL `https://host/dav/music`, username, key) | client-architecture          |

## Amendments to core changes

- **A1, api-gateway (`AuthMethods::Delegated`, implemented in Music group 21).** A protocol route may declare `auth: Delegated`: the `Authenticate`, `RequireScope`, `HouseholdBinding` and `PrincipalRateLimit` layers do not reject the request; instead the handler gets a `ProtocolAuth` service (SDK trait, `ctx.protocol_auth()`, no capability needed because protocol routes already require registration) with `authenticate(cred: AppPasswordCredential, scopes: &[Scope]) -> Result<Principal, Problem>` that runs the same verifier, household binding, module-enablement check and rate limits and returns the problem the layers would have produced. `AppPasswordCredential` is `UserPassword { username, password } | Key(secret)`. This keeps vendor dialects (Subsonic's parameter names, its error codes) in the module, as `openspec/config.yaml` requires of compatibility layers. Music implements A1 and A4 itself in task group 21 ("Delegated protocol authentication", reconciliation F15), before its OpenSubsonic groups.
- **Writes from job and event scopes** (formerly A2 and A3). Settled by reconciliation F3: Files owns the core-amendment group "Core: writes from job and event scopes" (`Authz::write`/`remove_object` with a job or event `TxScope` for the module's own types, `actor_type = 'system'`; `Blobs::reference` with `Grant::Receipt` in job and event scopes). `Grant::Source` is not added; Music no longer references Files' blobs at all (D3).
- **A4, identity.** (implemented in Music group 21) `AppPasswordVerifier::verify_key(secret)` that looks an app password up by hash alone (the `stube_app_` value is 256 random bits, so no username is needed to locate it), applies the same state checks and failure buckets (`app_password:ip`), and returns the same `Principal`.
- **Core-foundation Music walkthrough.** Transcoding is not a `JobKind` and its output is not a derived blob: it runs per request and its cache lives in `scratch` (brief: "caching transcodes in scratch"), so transcodes never count against household quotas and are rebuilt on demand. Artwork is the derived blob data. The walkthrough's gap (2) is closed by D16; gap (1) is resolved by D9 (token auth unsupported, error 41). Protocol id is `opensubsonic`.

## Risks / Trade-offs

- [Visibility via `source->view` makes list endpoints depend on `list_objects` over all tracks] → `all_objects` fast path for shared libraries; no module-level cross-request visibility cache, so role and structural revisions stay authoritative; album/artist lists derived in SQL. The core authorization service may reuse candidate sets under its type and membership revisions.
- [Artist `track->view` checks scale with an artist's track count] → single-object checks use the authz cache; lists never check per row; the check stops at the first visible track.
- [Arrow into `files/file` couples Music's authz types to Files' type names] → binding decision 1 fixes those names; when Files is disabled for a household, its tuples stay and its checks still evaluate (authorization D14), so Music keeps working on existing data.
- [ffmpeg is a large native attack surface fed with user files] → no network protocols, no user strings in arguments, no `file` protocol, a pinned input demuxer, input only through stdin or one inherited descriptor, Landlock on Linux, `-threads 1`, timeout, empty environment, killed on disconnect; distribution pins and updates the build (N10). A later change can add seccomp/landlock confinement.
- [Tag parsing of hostile files] → `lofty` is pure Rust; allocation and picture size limits; parse in `spawn_blocking` with a time budget; failures index the file with fallbacks instead of failing the library.
- [No token auth breaks some older clients (e.g. DSub defaults)] → they work with "legacy/plain" authentication and an app password; error 41 tells modern clients to switch; the decision is reversible by adding a sealed secret later.
- [Live transcodes cannot be byte-range seeked] → `offset` restarts the transcode at the seek point; completed transcodes are cached with ranges.
- [Job/event-scope authz writes and receipt grants come from Files' core-amendment group] → Music's subscriber and artwork groups carry it as a requirement; until it lands they cannot merge.
- [Trashed files stay viewable in authorization] → Music filters `trashed_at` on every path, and a test per path (REST, MCP, Subsonic, search, stream, artwork) proves it.

## Migration Plan

- **Forward.** Migration `m_music/0001_music.sql` creates the schema's tables and RLS (schema-only, no data); `0004_indexed_at.sql` adds the nullable timestamp set only by successful index writes; `0005_link_uploads.sql` adds the nullable `link_id` to `tracks` and `folder_images`, null for every existing row; `0006_file_catch_up.sql` adds the table with the place of a catch-up (rollback: as for every migration, the backup from before the update); `0008_album_covers.sql` adds the covers of each folder of an album and `albums.cover_source`, which the artwork job fills. Migration rollback is forward-only (R23); restoring a pre-upgrade backup removes the column. Enabling the module (default on) creates backfill lanes; the backfill indexes existing audio files. Large libraries index in the background at the `media` queue's fairness share; the UI shows progress from `GET /library`.
- **Rollback.** Forward-only (R23): restore the pre-upgrade backup and start the previous binary. For this first release, rollback is disabling the module and purging its data (`DELETE /api/v1/household/modules/music/data`), or `DROP SCHEMA m_music CASCADE`; Music's blob references are then released by the purge and its derived blobs collected by GC. No user data is lost because audio stays in Files.
- **Scratch.** The `[scratch]` section is new with defaults; no migration.

## Open Questions

- Whether the General app can keep audio playing in the background (N9); until then, mobile listening relies on Subsonic clients.
- A `media.transcode` host import for WASM modules.
