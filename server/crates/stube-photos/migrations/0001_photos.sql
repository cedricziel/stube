-- photos migration 1 (photos design D18): assets, their overrides, per-account state,
-- derivatives and XMP sidecars, each isolated per household. Forward-only.

CREATE TABLE assets (
  household_id uuid NOT NULL, id uuid NOT NULL,
  file_id uuid NOT NULL, content_version bigint NOT NULL, file_etag text,
  origin text NOT NULL CHECK (origin IN ('managed','external')),
  kind text NOT NULL CHECK (kind IN ('photo','video')),
  media_type text NOT NULL, size bigint NOT NULL CHECK (size >= 0),
  file_name text NOT NULL, folder_path text NOT NULL,
  content_blake3 bytea CHECK (octet_length(content_blake3) = 32),
  state text NOT NULL CHECK (state IN ('pending','ready','failed')), error_code text,
  trashed_at timestamptz,
  width integer, height integer, orientation smallint, duration_ms integer, video_codec text,
  taken_local timestamp NOT NULL, taken_at timestamptz NOT NULL, tz_offset_min smallint,
  tz_known boolean NOT NULL DEFAULT false,
  taken_source text NOT NULL,
  latitude double precision CHECK (latitude BETWEEN -90 AND 90),
  longitude double precision CHECK (longitude BETWEEN -180 AND 180),
  altitude real, place_city text, place_region text, place_country text,
  camera_make text, camera_model text, lens text, f_number real, exposure_s real, iso integer,
  focal_mm real,
  description text, rating smallint CHECK (rating BETWEEN 0 AND 5), motion_of uuid,
  thumbhash bytea,
  revision bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, file_id));
CREATE INDEX assets_timeline ON assets (household_id, taken_local DESC, id DESC)
  WHERE trashed_at IS NULL AND motion_of IS NULL;
CREATE INDEX assets_blake3 ON assets (household_id, content_blake3);
CREATE INDEX assets_folder ON assets (household_id, folder_path text_pattern_ops);
CREATE INDEX assets_geo ON assets (household_id, latitude, longitude) WHERE latitude IS NOT NULL;
SELECT core.enable_tenant_isolation('assets');

CREATE TABLE asset_overrides (household_id uuid NOT NULL, asset_id uuid NOT NULL,
  description text, taken_local timestamp, tz_offset_min smallint,
  latitude double precision, longitude double precision,
  location_cleared boolean NOT NULL DEFAULT false, updated_by uuid NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
SELECT core.enable_tenant_isolation('asset_overrides');

CREATE TABLE asset_account_state (household_id uuid NOT NULL, asset_id uuid NOT NULL,
  account_id uuid NOT NULL,
  favourite boolean NOT NULL DEFAULT false, archived boolean NOT NULL DEFAULT false,
  hidden boolean NOT NULL DEFAULT false,
  version bigint NOT NULL DEFAULT 1, updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, account_id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
CREATE INDEX asset_account_state_account ON asset_account_state (household_id, account_id)
  WHERE favourite OR archived OR hidden;
SELECT core.enable_tenant_isolation('asset_account_state');

CREATE TABLE derivatives (household_id uuid NOT NULL, asset_id uuid NOT NULL,
  variant text NOT NULL CHECK (variant IN ('thumb','preview')),
  format text NOT NULL CHECK (format IN ('webp','jpeg','avif')),
  blob_hash text NOT NULL, width integer NOT NULL, height integer NOT NULL,
  bytes bigint NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, variant, format),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
SELECT core.enable_tenant_isolation('derivatives');

-- Sidecar files pair with an image by folder and stem; `asset_id` is filled in when the
-- image is known.
CREATE TABLE sidecar_files (household_id uuid NOT NULL, file_id uuid NOT NULL,
  content_version bigint NOT NULL, folder_path text NOT NULL, stem text NOT NULL,
  full_name text NOT NULL, asset_id uuid,
  PRIMARY KEY (household_id, file_id));
CREATE INDEX sidecar_files_pair ON sidecar_files (household_id, folder_path, stem);
SELECT core.enable_tenant_isolation('sidecar_files');

CREATE TABLE stube_sidecars (household_id uuid NOT NULL, asset_id uuid NOT NULL,
  blob_hash text NOT NULL, revision bigint NOT NULL,
  PRIMARY KEY (household_id, asset_id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
SELECT core.enable_tenant_isolation('stube_sidecars');
