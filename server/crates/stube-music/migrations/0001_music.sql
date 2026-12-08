-- music migration 1 (music design D4): the library Music derives from Files, each table
-- isolated per household. Forward-only; nothing lives outside this schema, so the rollback
-- path is `DROP SCHEMA m_music CASCADE`.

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
  album_key text NOT NULL,                    -- design D6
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
  explicit text CHECK (explicit IN ('explicit','clean')), artwork_id uuid,
  revision bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, file_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums);
CREATE INDEX tracks_album ON tracks (household_id, album_id, disc_no, track_no);
CREATE INDEX tracks_folder ON tracks (household_id, space_id, folder_path);
CREATE INDEX tracks_live ON tracks (household_id, album_id) WHERE trashed_at IS NULL;
CREATE INDEX tracks_title ON tracks (household_id, title_key);
CREATE INDEX tracks_genres ON tracks USING gin (household_id, genres);   -- btree_gin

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

SELECT core.enable_tenant_isolation(t) FROM unnest(ARRAY[
  'artists','artwork','albums','album_artists','tracks','track_artists','folder_images',
  'playlists','playlist_entries','annotations','plays','play_queues']::regclass[]) t;
