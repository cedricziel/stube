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

- A household music library that appears without user action from the audio files in Files (managed and external mounts), stays current as files change, and never stores a second copy of the audio.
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
    .contract("^1")
    .capabilities(&[Db, Blobs, Search, Jobs, Events, Mcp, Authz, Scratch])
    .protocols(&["opensubsonic"])
    .default_enabled(true)
```

No `requires`: Music learns about files only from events (like Photos). No `activity`: library changes are machine-made and would flood the feed; playlist edits are too minor for it in the MVP.

| contribution                         | items                                                                                                                                                                                   |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `RouteSpec` (major 1)                | the REST table in D10                                                                                                                                                                   |
| `ProtocolSpec`                       | `/dav/music/rest/{method}` and `/dav/music/rest/{method}.view`, methods GET and POST, `streaming: true`, `auth: Delegated`, `error_format: Raw` (D9)                                     |
| `AuthzTypeDef`                       | `music/track`, `music/album`, `music/artist`, `music/playlist` (D7)                                                                                                                     |
| `ObjectResolver`                     | one per type (D7)                                                                                                                                                                       |
| `EventType`                          | `dev.stube.music.{track,album,artist,playlist}.{created,updated,deleted}` (D13)                                                                                                         |
| `EventSubscriber`                    | `music.files` (`dev.stube.files.file.*`, `backfill: true`), `music.folders` (`dev.stube.files.folder.moved`, `…deleted`), `music.membership` (`dev.stube.core.membership.removed`)      |
| `JobKind`                            | `music.index` (queue `media`, lease 5 min, 5 attempts), `music.album-refresh` (queue `media`, lease 1 min), `music.artwork` (queue `media`, lease 2 min), `music.rescan` (queue `media`) |
| `SearchSource`                       | the four types (D12)                                                                                                                                                                    |
| `ToolSpec`, `ResourceSpec`, `ParityExemption` | D11                                                                                                                                                                            |
| `ClientSurface`                      | D15                                                                                                                                                                                     |
| `SettingsSchema`                     | account: `stream_format`, `max_bitrate_kbps`, `share_now_playing` (D17)                                                                                                                 |
| `Exporter`                           | `m3u8`, `json`, `listenbrainz-jsonl` (D14)                                                                                                                                              |
| `PurgeHook`                          | default table purge plus the household's transcode cache directory (D14)                                                                                                                |

No `SnapshotSource`: no module derives data from music objects in the MVP.

### D3. Source content: managed blobs and external mounts

A track's bytes live in Files. Two kinds exist (brief decisions 2 and 3):

- **Managed**: the file event carries the BLAKE3 hash of a blob that Files references. Music references the same blob from the track's global ID (D5) and reads it with `Blobs::read(scope, track_gid, hash, range)`. No copy is made; the household is not charged twice (blob-storage charges per (account, blob); Music's reference has `account_id` NULL, so it is charged to the household like other derived references).
- **External**: the file event carries `{mount, rel_path, size, mtime}` and no blob. Music reads the bytes through the external-content read path that Files or the SDK provides (Cross-change need N2), with the same `ByteRange` semantics. The track row stores the locator, never a host path.

`SourceReader` inside the module hides the difference:

```rust
enum SourceRef { Blob { hash: BlobHash }, External { mount: String, rel_path: String, size: u64, mtime: OffsetDateTime } }
trait SourceReader { fn read(&self, scope: &TxScope, track: &GlobalId, src: &SourceRef, range: ByteRange) -> BoxFuture<'_, Result<BlobRead, SourceError>>; }
```

`RangedSource` adapts it to `std::io::Read + Seek` for `lofty` with a 256 KiB block cache and at most 64 range reads per parse, so tag reading fetches the head and tail of a file, not the whole file. A mount that is offline or a path that no longer resolves gives `SourceError::Unavailable`, which maps to 503 `urn:stube:problem:music:source-unavailable`; the track stays in the library.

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
  source_kind text NOT NULL CHECK (source_kind IN ('blob','external')),
  content_hash text, mount_id text, mount_path text, mount_mtime timestamptz,
  size bigint NOT NULL, mime text NOT NULL, folder_path text NOT NULL, file_name text NOT NULL,
  state text NOT NULL CHECK (state IN ('pending','indexed','failed')), error_code text,
  tag_status text NOT NULL DEFAULT 'none' CHECK (tag_status IN ('none','partial','full')),
  container text, codec text, duration_ms integer, bitrate_kbps integer, sample_rate integer,
  bit_depth smallint, channels smallint, seekable_input_required boolean NOT NULL DEFAULT false,
  title text NOT NULL, sort_title text NOT NULL, title_key text NOT NULL,
  album_id uuid, disc_no smallint, disc_total smallint, disc_subtitle text, track_no smallint, track_total smallint,
  year smallint, release_date text, original_date text, genres text[] NOT NULL DEFAULT '{}',
  bpm smallint, comment text, isrc text[] NOT NULL DEFAULT '{}',
  mbid_recording uuid, mbid_track uuid, replay_gain jsonb, lyrics jsonb,
  explicit text CHECK (explicit IN ('explicit','clean')), artwork_id uuid,
  revision bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, file_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums);
CREATE INDEX tracks_album ON tracks (household_id, album_id, disc_no, track_no);
CREATE INDEX tracks_folder ON tracks (household_id, folder_path);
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
  folder_path text NOT NULL, role text NOT NULL CHECK (role IN ('album','artist')), priority smallint NOT NULL,
  source_kind text NOT NULL, content_hash text, mount_id text, mount_path text, mount_mtime timestamptz, size bigint NOT NULL,
  PRIMARY KEY (household_id, file_id));
CREATE INDEX folder_images_path ON folder_images (household_id, folder_path, priority);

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

`artwork_id` columns are plain `uuid` (no foreign key) because artwork rows are replaced independently; the album-refresh job repairs dangling ids. Play counts and last-played times come from `plays` by index; there is no counter column to drift.

### D5. Library pipeline

```
files event ──► music.files subscriber (DeliveryTx) ──► upsert tracks row (pending) + blob/authz refs
                                                       └► enqueue music.index {file_id}  (dedup index:<file_id>)
music.index job ──► read head/tail via SourceReader ──► lofty parse ──► normalise (D6)
                └► one HouseholdTx: track fields, artists, album assignment, artwork link,
                   authz tuples, search doc, events ──► enqueue music.album-refresh {album} (dedup)
```

**Filter.** The subscriber acts on files whose MIME type is in the audio allowlist (`audio/mpeg`, `audio/flac`, `audio/x-flac`, `audio/ogg`, `audio/opus`, `audio/vorbis`, `application/ogg`, `audio/mp4`, `audio/x-m4a`, `audio/aac`, `audio/wav`, `audio/x-wav`, `audio/aiff`, `audio/x-aiff`, `audio/x-ape`, `audio/wavpack`, `audio/x-wavpack`, `audio/x-ms-wma`) or whose name matches a folder-image pattern (D6). Everything else is acknowledged and ignored. `.snapshot` records from the backfill are handled exactly like `created`.

**Ordering and idempotency.** Each file event carries `subject_version`. The handler ignores an event whose version is lower than or equal to the stored `file_version` (snapshot records may repeat a version; equal versions are no-ops), so redelivery and the backfill/live overlap (jobs-and-events D12) are harmless.

**Created/updated/snapshot.** In the delivery transaction: upsert the `tracks` row keyed by `file_id` (new rows get `id = Id::new()`, `state = 'pending'`, `title` = file name without extension); for a managed file, `Blobs::reference(tx, hash, track_gid, <event-scope grant>, hint "music/<folder>/<name>")` and, when the hash changed, `release` of the old one (Cross-change need N3); write the authz tuple `music/track:T#source@files/file:F` (Cross-change need N4); enqueue `music.index`. When only the name or folder changed and the content did not, the job is still enqueued (folder-based album keys may change) but skips the parse.

**Moved.** Updates `folder_path`/`file_name`, bumps `revision`, re-enqueues `music.index` with `reparse: false`.

**Deleted** (including Files moving a file to its trash, Cross-change need N1). Deletes the track row (cascade to `track_artists`), deletes its playlist entries, sets `plays.track_id = NULL`, releases the blob reference, calls `Authz::remove_object`, `Search::remove`, publishes `track.deleted`, and enqueues `music.album-refresh` for its album and each credited artist. Annotations of the track are deleted.

**Folder events** (`music.folders`, no backfill). `folder.moved {old_path, new_path}` rewrites the `folder_path` prefix of tracks and folder images in one statement and enqueues album refreshes for affected albums; `folder.deleted` is a no-op when Files also emits per-file deletions, otherwise deletes the subtree (whichever Files specifies; N1).

**Index job.** Runs `lofty` in `spawn_blocking` with `ParseOptions` limits (no picture larger than 20 MiB, allocation limit 64 MiB, 30 s budget), then opens one `HouseholdTx` and re-reads the track row `FOR UPDATE`; if `file_version` advanced since the job read it, the job exits `Done` (the newer event enqueued another run). Outcomes: tags parsed (`indexed`, `tag_status = full|partial`), no tags (`indexed`, `none`, file-name fallbacks), unreadable (`failed`, `error_code` `tags-unreadable`, the track stays playable with fallbacks), source unavailable (`Retry`). The job detects MP4/M4A files whose `moov` atom follows `mdat` and sets `seekable_input_required` (D8).

**Album refresh job.** Recomputes an album's `track_count`, `duration_ms`, union of genres, compilation flag, album artists, artwork choice (D6) and the album's authz tuples; deletes the album (and publishes `album.deleted`) when no tracks remain; likewise deletes artists with no album credit and no track credit. It is deduplicated per album/artist, so a 500-track import triggers one refresh per album.

**Rescan.** `POST /library/rescan` (household `manage`) enqueues `music.rescan`, which pages through tracks and enqueues `music.index {reparse: true}` for each (deduplicated). Discovery of files Music never heard of is the backfill's job, not rescan's.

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

**Album key.** In order: `mb:<MUSICBRAINZ_ALBUMID>`; else `tag:<album artist keys joined>|<album title key>` when an album artist is tagged or the track is a compilation (album artist "Various Artists"); else `dir:<folder_path>|<album title key>`. A track without an album tag gets `dir:<folder_path>|` and the folder name as album title. This keeps two different albums both titled "Greatest Hits" apart and joins multi-disc albums split into `CD1/`, `CD2/` only when they carry the same album artist or MBID.

**Album artists.** The tagged album artist(s); otherwise, for `dir:` albums, the single track artist when all tracks share it, else the synthetic `Various Artists` artist (`kind = 'various'`, one per household) and `compilation = true`.

**Compilations.** `compilation = true` when any track has `TCMP`/`COMPILATION`/`cpil` = 1, the MusicBrainz release type contains `compilation`, or the album artist key equals one of `various_artists_names` (default `["various artists", "various", "va"]`). Compilations list under `Various Artists` and under each track artist's "appears on" section.

**Missing values.** No title → file name without extension; no artist → the synthetic `Unknown Artist` (`kind = 'unknown'`).

**Artwork.** Candidates per album, best first: the front-cover picture (`APIC` type 3, FLAC `PICTURE` type 3, MP4 `covr`) of the lowest disc/track that has one; any other embedded picture; a folder image in the album's folder by priority `cover`, `folder`, `front`, `album`, `albumart` (case-insensitive, `.jpg`, `.jpeg`, `.png`, `.webp`). Artist artwork: a folder image named `artist.*` in the parent folder of the artist's album folders, else the artwork of the artist's most recent album. Embedded pictures are decoded once per distinct content hash: the original is stored with `Blobs::put` and referenced from the artwork's global ID (`Grant::Receipt`, hint `music/artwork/<id>/original.<ext>`); folder images are read in place through `SourceReader` and not copied. The `music.artwork` job derives JPEG sizes 128, 300, 600 and 1200 px (longest edge, never upscaled, quality 85, EXIF orientation applied, metadata stripped) as derived blobs referenced from the artwork (brief decision 2). Images whose header declares more than 64 megapixels or that fail to decode are skipped (`error_code` `artwork-unreadable`), and the next candidate is used.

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

- A track is visible exactly when its source file is (`source->view`), so a file shared to one member, moved into a private folder or trashed changes music visibility with no music-specific state. Albums and artists are visible when at least one of their tracks is; their titles therefore never leak from private folders. Tuples: one per track (`source`), one per (album, track) and one per (artist, credited track), written by the index and refresh jobs (Cross-change need N4).
- Tracks, albums and artists are not shareable in Music; sharing the files is how a library is shared. Playlists are shareable through authorization's sharing endpoints (shares, groups, household audiences); share links to playlists are out of scope (`core/link` is not a playlist sharee).
- Every REST handler, MCP tool and Subsonic method checks before touching data: single objects through `Authz::access(p, required, obj)` (404 `not-found` when invisible, 403 `forbidden` when visible but the permission is missing); lists through the visible-track set below. Personal data (annotations, plays, queue) is keyed by `account_id = principal.account_id` and never readable by another account.
- **Visible-track set.** List endpoints call `Authz::list_objects(p, "view", "music/track")`. When it returns `all_objects` (the common family case: the household's music is in shared folders), queries run unfiltered over the household. Otherwise the ids are paged in and kept in an in-memory set keyed by `(household, account, acl_epoch)` for 60 s, and queries join against it (`= ANY($ids)`). Album and artist lists are derived from visible tracks in SQL, not checked per row.
- **Playlists and hidden tracks.** A playlist's entries are filtered to tracks the caller can view; positions are renumbered in the response and no count of hidden entries is returned. Entry-wise edits (append, remove by entry id, move) work for editors regardless of hidden entries; a full replacement fails with 409 `urn:stube:problem:music:playlist-has-hidden-entries` when the playlist holds entries the caller cannot see, so an editor cannot silently delete them.
- **Object resolution.** Resolvers return `{title, subtitle, icon, mime, updated_at, deep_link, web_url}`: track (title; "artist · album"; `music-track`; the track's MIME; `/music/track/{id}`), album (title; album artists; `music-album`), artist (name; "n albums"; `music-artist`), playlist (name; "n tracks"; `music-playlist`).

### D8. Streaming and transcoding

**Route.** `GET /api/music/v1/tracks/{id}/stream?format=&bitrate=&offset=&download=`, `RouteMeta { scope: Read, streaming: true, idempotency: None }`, also `HEAD`.

**Decision.** `format` ∈ `raw` (default), `mp3`, `opus`, `aac`. `bitrate` (kbps) is clamped to the profile's allowed set. The server serves the original when `format=raw`, or when `format` equals the source codec and the source bitrate is at most `bitrate`; otherwise it transcodes.

**Originals.** Served through `SourceReader` with `ByteRange` from the `Range` header (single range; multi-range requests get the full representation, as RFC 9110 §14.2 allows). Responses: 200 with `Content-Length`, 206 with `Content-Range`, 416 `urn:stube:problem:blobs:range-not-satisfiable` with `Content-Range: bytes */<size>`; `Accept-Ranges: bytes`; strong `ETag` `"<content hash>"` (external: `"x-<sha256(mount, path, size, mtime)>"`); `If-None-Match` → 304, `If-Range` honoured; `Cache-Control: private, no-cache`; `Content-Type` = the track's MIME; `download=true` adds `Content-Disposition: attachment; filename*=UTF-8''<file name>` (RFC 6266).

**Profiles.**

| format | codec / container          | Content-Type | bitrates (kbps)                   | default |
| ------ | -------------------------- | ------------ | --------------------------------- | ------- |
| `mp3`  | `libmp3lame` CBR, MP3      | `audio/mpeg` | 96, 128, 160, 192, 256, 320       | 192     |
| `opus` | `libopus` VBR, Ogg         | `audio/ogg`  | 64, 96, 128, 160, 192, 256        | 128     |
| `aac`  | `aac` (native) LC, ADTS    | `audio/aac`  | 96, 128, 160, 192, 256            | 192     |

**ffmpeg invocation.** Built from a fixed template; the only variable parts are validated integers and a scratch path:

```
ffmpeg -hide_banner -nostats -loglevel error -protocol_whitelist pipe,file
       [-ss <offset>] -i pipe:0 | -i file:<scratch path>
       -map 0:a:0 -vn -sn -dn -map_metadata -1 -threads 1
       -c:a <codec> -b:a <bitrate>k -ar 48000|44100 -ac 2 -f <mp3|ogg|adts> pipe:1
```

The source streams into stdin through `SourceReader`. When `seekable_input_required` is set (MP4 with `moov` after `mdat`), the source is first copied into the scratch directory (`src/<key>`, evicted with the cache) and passed as a file. The child gets an empty environment, the scratch directory as working directory, `kill_on_drop`, and is killed when the client disconnects or after `transcode_timeout` (default 30 min). `-ss` before `-i` makes the offset a decoder-side skip (OpenSubsonic `transcodeOffset`).

**Live response.** 200, `Transfer-Encoding: chunked`, `Accept-Ranges: none`, no `ETag`; a `Range` header is ignored. Clients seek in transcoded streams by requesting a new `offset`. Subsonic requests with `estimateContentLength=true` get `Content-Length = ceil(duration_s × bitrate / 8)` and the body is padded or truncated to exactly that length (padding with the codec's silence frames is not attempted; the stream ends early and clients treat the short read as end of track, which is how other servers behave).

**Cache.** A transcode with `offset = 0` is teed into `<scratch>/transcodes/<household>/<key>.part`, where `key = sha256(source identity ‖ profile ‖ bitrate ‖ profile_version)`, and renamed to `<key>.<ext>` when ffmpeg exits 0; a failed or aborted run deletes the part file. A cached entry is served like an original (200/206/416, `Content-Length`, strong `ETag "t-<key>"`). Two concurrent requests for the same key: the second waits up to 2 s for the first to finish its header, then streams from the growing part file (tail-follow), so a popular track is transcoded once. Eviction is LRU by last access to stay under `transcode_cache_bytes` (default 2 GiB, at most the module's scratch quota); entries are per household, never shared across households, and the whole directory is wiped on restart by the scratch provider.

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
| `GET /artwork/{id}?size=`                         | `view` on any album, artist or track using it        | —           | streaming, `ETag`, `Cache-Control: private, max-age=86400`                                             |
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

List responses use the gateway's `Page<T>` with sealed cursors (R30). Item shapes: track `{id, title, artists[{id, name}], album{id, title}, album_artists, disc, track, duration_ms, year, genres, codec, bitrate_kbps, sample_rate, bit_depth, channels, size, mime, file, artwork, starred_at, rating, play_count, last_played_at, mbid, replay_gain, revision}`; global ids in REST bodies are full `stube:music:…` strings.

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

`ParityExemption`s: `GET /tracks/{id}/stream` and `GET /artwork/{id}` (binary media; an agent gets the track's metadata and its web deep link instead) and `POST /plays` with `submission` (a play is a client playback event; an agent does not listen). `ResourceSpec`s `music/track`, `music/album`, `music/artist`, `music/playlist` (`application/json`, not listable) return the same JSON as the `GET` routes. Output trust is `UserControlled` (tags are user data). Tool and resource visibility follow mcp-host: hidden when the module is off for the household.

### D12. Search

`SearchSource`s for the four types, permission `view`, no embedding spaces. Documents:

| type     | title         | body                                                              | facets                                             |
| -------- | ------------- | ----------------------------------------------------------------- | -------------------------------------------------- |
| track    | title         | artists, album, album artists, composer, genres, year, comment    | `kind=track`, `genre`, `year`, `artist`            |
| album    | title         | album artists, track titles (first 200), genres, year, label      | `kind=album`, `genre`, `year`, `artist`            |
| artist   | name          | album titles                                                      | `kind=artist`                                      |
| playlist | name          | comment, track titles (first 200)                                 | `kind=playlist`                                    |

`revision` = the row's `revision`. Documents are submitted in the transaction that changes the row; removals in the deleting transaction. `DocumentSource` pages each table by `(id)` for reindex. Results render through the resolvers (D7), so the global search window opens Music at the right object.

### D13. Events

**Emitted** (`EventType`, `client_visible: true`, `read_permission: "view"`), committed in the changing transaction with `subject_version = revision`:

- `dev.stube.music.track.created|updated|deleted`: data `{album, artists: [gid], file}`.
- `dev.stube.music.album.created|updated|deleted`: data `{artists: [gid], track_count}`.
- `dev.stube.music.artist.created|updated|deleted`: data `{}`.
- `dev.stube.music.playlist.created|updated|deleted`: data `{owner, entry_count}`.

Data carries ids and counts, never titles: titles reach clients through resolution and authorization. Annotations, plays and the queue emit nothing (they are private and change at playback rate).

**Consumed:** `dev.stube.files.file.created|updated|moved|deleted` and `dev.stube.files.file.snapshot` (`music.files`, backfill), `dev.stube.files.folder.moved|deleted` (`music.folders`), `dev.stube.core.membership.removed` (`music.membership`: deletes the departed account's annotations, plays and queue in that household, and transfers ownership of its playlists to the household owner, the `owner` membership with the earliest `created_at`, as blob-storage does for charges). `dev.stube.core.module.enabled` and `module.purged` are handled by the backfill machinery (jobs-and-events D12), which re-delivers snapshots.

### D14. Portability, export and purge

**On disk.** Music writes no user data to disk: audio stays in Files; artwork originals and derived sizes are blobs under the household prefix with hints `music/artwork/<artwork id>/{original,128,300,600,1200}.<ext>`, so the blob manifest names them; the transcode cache lives in scratch and is discarded on restart. The library metadata is derived from tags and is rebuildable by re-enabling the module.

**Exporter** (`Exporter::formats`: `{name: "m3u8", standard: "Extended M3U (de-facto; UTF-8 .m3u8)", ext: "m3u8"}`, `{name: "json", standard: "RFC 8259", ext: "json"}`, `{name: "listenbrainz-jsonl", standard: "ListenBrainz JSON listen format", ext: "jsonl"}`):

- `music/playlists/<sanitised name>-<id8>.m3u8`: `#EXTM3U`, then per visible entry `#EXTINF:<seconds>,<artist> - <title>` and the path of the track's file relative to the playlist file inside the archive (`../../files/<path>`, matching the Files exporter's `files/` tree, Cross-change need N6). Entries whose file is on an external mount carry the mount-relative path the Files tree shows for the attached folder; a player outside Stube resolves them when that folder is copied alongside.
- `music/favourites.json`: `{tracks|albums|artists: [{id, title, artists, starred_at, rating}]}` for the exporting account.
- `music/listens.jsonl`: one ListenBrainz-style listen per line (`listened_at`, `track_metadata {artist_name, track_name, release_name, additional_info {duration_ms, recording_mbid, release_mbid}}`) for the exporting account.
- Account export: playlists the account owns, its favourites and its listens. Household export: every playlist in the household plus the requesting owner's own favourites and listens; other members' listening history is personal and leaves only through their own account export.

**Purge.** The `PurgeHook` runs the default table purge (all `m_music` tables in reverse foreign-key order) and deletes `<scratch>/transcodes/<household>/`. Blob references, authz tuples and search documents are purged by their owners' `module.purged` subscribers. Household deletion follows the core's household purge for module data.

### D15. Web UI

Built against the client-architecture module contract (brief decision 4): the bundle exports `mount(el, ctx) -> { unmount() }`, uses only `ModuleContext` (api fetch with the BFF session cookie, navigate, theme tokens, window id/title, open object, drag-and-drop, background surfaces) and imports neither the shell nor another module.

**Surfaces.**

- `ClientSurface`: nav `{name: "Music", icon: "music"}`; routes `/music`, `/music/albums`, `/music/artists`, `/music/tracks`, `/music/genres`, `/music/playlists`, `/music/favourites`, `/music/history`, `/music/album/{id}`, `/music/artist/{id}`, `/music/playlist/{id}`, `/music/track/{id}`, `/music/queue`, `/music/play/file/{id}`; `open_with` `audio/*` → `/music/play/file/{id}`.
- **Window** (one or more): library views (albums grid with artwork; artists list grouped by initial; virtualised tracks table with sortable columns; genres; playlists; favourites; history), detail pages, a module-local filter box (`q`), and the queue view.
- **Background surface `player`**: registered when the shell loads and the module is enabled for the household. It owns the single `HTMLAudioElement`, the queue state and the Media Session (`navigator.mediaSession`: metadata with artwork, play/pause/next/previous/seek handlers). It renders the mini-player into the shell's mini-player host: artwork, title, artist, play/pause, previous, next, seek bar with elapsed/remaining time, volume, shuffle, repeat (off/all/one), a queue popover, and a button that opens or focuses a Music window at the current track. It keeps playing when every Music window is closed and while other apps' windows are used; it stops only on sign-out, household switch, pause, or module disable.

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
- Contract version: additive (new service trait and accessor), minor bump. WIT: a `scratch` host import with `create: func(rel: string) -> result<output-stream, scratch-error>`, `open: func(rel: string) -> result<input-stream, scratch-error>`, `remove`, `usage`; a WASM guest could alternatively receive the directory as a `wasi:filesystem` preopen.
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
| N1 | `dev.stube.files.file.*` events (and `.snapshot` records) carrying `subject_version` and data `{name, path, parent, mime, size, content}` where `content` is `{kind: "blob", blake3}` or `{kind: "external", mount, rel_path, mtime}`; `deleted` when a file goes to the trash and `created` on restore; folder moves either as per-file `moved` events or as `dev.stube.files.folder.moved {old_path, new_path}`, and folder deletion as per-file `deleted` events | files                        |
| N2 | A read path for external-mount file content usable by other modules without calling Files: `ByteRange` reads (stream plus size and a change token) by `{mount, rel_path}`, confined to the household's attached mounts, with symlink and traversal defence and an "unavailable" error when the mount is offline | files (or a core SDK service it proposes) |
| N3 | A blob grant usable in host-minted event and job scopes, where no `Principal` exists: reference a blob from Music's own object when the delivered event's source object references that hash in the same household (account charge NULL). Photos needs the same | blob-storage (amendment A2)  |
| N4 | Writing authz tuples of the module's own types (`music/track#source@files/file:…`, album/artist `track` tuples) from host-minted event and job scopes with no `Principal`; audited as the module | authorization (amendment A3) |
| N5 | `files/file` declares a `view` permission (the `source->view` arrow)                                                                                                                                                                        | files                        |
| N6 | The Files exporter writes the household tree under `files/<path>` with the same paths Files events report, so M3U8 entries resolve                                                                                                          | files                        |
| N7 | Delegated protocol authentication for credentials in query/form parameters (amendment A1) and key-only app-password verification (amendment A4)                                                                                            | api-gateway, identity        |
| N8 | Module UI contract: `mount(el, ctx)`, `ModuleContext` with api fetch, navigate, theme tokens, window title, open object, `application/x-stube-object` drag and drop, the client event stream, and **background surfaces**: a module-registered component that lives outside any window for the shell session, renders into the shell's mini-player host (desktop: shell chrome; mobile collapse: docked above bottom navigation), can open/focus the module's window, and is torn down on sign-out or household switch | client-architecture          |
| N9 | General app: hosting the Music bundle and its background surface; background audio when the app is backgrounded (a bridge to native audio session/MediaSession) or an explicit statement that playback stops when backgrounded | mobile-apps                  |
| N10 | A pinned `ffmpeg` build (with `libmp3lame`, `libopus`, native `aac`; no non-free components) in the server image on `PATH`, and the `scratch` directory on a local volume sized for the transcode cache | distribution                 |
| N11 | The Settings system app renders `SettingsSchema` (Music account settings) and the app-password page shows a "Subsonic / music apps" hint (server URL `https://host/dav/music`, username, key) | client-architecture          |

## Amendments to core changes

- **A1, api-gateway (`AuthMethods::Delegated`).** A protocol route may declare `auth: Delegated`: the `Authenticate`, `RequireScope`, `HouseholdBinding` and `PrincipalRateLimit` layers do not reject the request; instead the handler gets a `ProtocolAuth` service (SDK trait, `ctx.protocol_auth()`, no capability needed because protocol routes already require registration) with `authenticate(cred: AppPasswordCredential, scopes: &[Scope]) -> Result<Principal, Problem>` that runs the same verifier, household binding, module-enablement check and rate limits and returns the problem the layers would have produced. `AppPasswordCredential` is `UserPassword { username, password } | Key(secret)`. This keeps vendor dialects (Subsonic's parameter names, its error codes) in the module, as `openspec/config.yaml` requires of compatibility layers. Music uses it from task group 21.
- **A2, blob-storage.** `Grant::Source(&GlobalId)` (or an equivalent method) valid only in host-minted job and event scopes: succeeds when the source object references the hash in the scope's household; the reference has `account_id` NULL; any failure is `NotFound`.
- **A3, authorization.** An `Authz` write path for host-minted job and event scopes (no `Principal`), restricted to tuples whose object type belongs to the calling module, audited with the module id as actor.
- **A4, identity.** `AppPasswordVerifier::verify_key(secret)` that looks an app password up by hash alone (the `stube_app_` value is 256 random bits, so no username is needed to locate it), applies the same state checks and failure buckets (`app_password:ip`), and returns the same `Principal`.
- **Core-foundation Music walkthrough.** Transcoding is not a `JobKind` and its output is not a derived blob: it runs per request and its cache lives in `scratch` (brief: "caching transcodes in scratch"), so transcodes never count against household quotas and are rebuilt on demand. Artwork is the derived blob data. The walkthrough's gap (2) is closed by D16; gap (1) is resolved by D9 (token auth unsupported, error 41). Protocol id is `opensubsonic`.

## Risks / Trade-offs

- [Visibility via `source->view` makes list endpoints depend on `list_objects` over all tracks] → `all_objects` fast path for shared libraries; 60 s cached id sets keyed by ACL epoch; album/artist lists derived in SQL. A household with 100k tracks visible only partially pays one paged listing per minute per member.
- [Artist `track->view` checks scale with an artist's track count] → single-object checks use the authz cache; lists never check per row; the check stops at the first visible track.
- [Arrow into `files/file` couples Music's authz types to Files' type names] → binding decision 1 fixes those names; when Files is disabled for a household, its tuples stay and its checks still evaluate (authorization D14), so Music keeps working on existing data.
- [ffmpeg is a large native attack surface fed with user files] → no network protocols, no user strings in arguments, `-threads 1`, timeout, empty environment, scratch-only working directory, killed on disconnect; distribution pins and updates the build (N10). A later change can add seccomp/landlock confinement.
- [Tag parsing of hostile files] → `lofty` is pure Rust; allocation and picture size limits; parse in `spawn_blocking` with a time budget; failures index the file with fallbacks instead of failing the library.
- [No token auth breaks some older clients (e.g. DSub defaults)] → they work with "legacy/plain" authentication and an app password; error 41 tells modern clients to switch; the decision is reversible by adding a sealed secret later.
- [Live transcodes cannot be byte-range seeked] → `offset` restarts the transcode at the seek point; completed transcodes are cached with ranges.
- [Event-scope grants and authz writes depend on amendments A2, A3] → the subscriber groups carry them as requirements; until they land, groups 5 onward cannot merge.
- [External-mount reads depend on N2] → `SourceReader` isolates it; managed files work without it.

## Migration Plan

- **Forward.** Migration `m_music/0001_music.sql` creates the schema's tables and RLS (schema-only, no data). Enabling the module (default on) creates backfill lanes; the backfill indexes existing audio files. Large libraries index in the background at the `media` queue's fairness share; the UI shows progress from `GET /library`.
- **Rollback.** Forward-only (R23): restore the pre-upgrade backup and start the previous binary. For this first release, rollback is disabling the module and purging its data (`DELETE /api/v1/household/modules/music/data`), or `DROP SCHEMA m_music CASCADE`; Music's blob references are then released by the purge and its derived blobs collected by GC. No user data is lost because audio stays in Files.
- **Scratch.** The `[scratch]` section is new with defaults; no migration.

## Open Questions

- Whether Files reports folder moves per file or per folder (N1); both are handled, but the choice affects event volume on large moves.
- Whether the General app can keep audio playing in the background (N9); until then, mobile listening relies on Subsonic clients.
- A `media.transcode` host import for WASM modules.
