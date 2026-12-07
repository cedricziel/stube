-- files migration 1 (files design D2): spaces, the node tree, mounts and WebDAV
-- properties and locks, each isolated per household. Forward-only.

CREATE TABLE spaces (
  household_id uuid NOT NULL, id uuid NOT NULL,
  kind text NOT NULL CHECK (kind IN ('home','shared')),
  account_id uuid,                                   -- home owner; NULL for shared
  name text NOT NULL, name_key text NOT NULL,        -- shared: display name; home: '' (rendered per viewer)
  root_id uuid NOT NULL,
  orphaned_from uuid,                                -- home of a removed member, handed to the owner (D20)
  created_at timestamptz NOT NULL DEFAULT now(), created_by uuid,
  PRIMARY KEY (household_id, id),
  CONSTRAINT spaces_home_owner CHECK ((kind = 'home') = (account_id IS NOT NULL OR orphaned_from IS NOT NULL)));
CREATE UNIQUE INDEX spaces_home ON spaces (household_id, account_id) WHERE kind = 'home' AND account_id IS NOT NULL;
CREATE UNIQUE INDEX spaces_shared_name ON spaces (household_id, name_key) WHERE kind = 'shared';

CREATE TABLE nodes (
  household_id uuid NOT NULL, id uuid NOT NULL,
  kind text NOT NULL CHECK (kind IN ('folder','file')),
  space_id uuid NOT NULL,
  parent_id uuid,                                    -- NULL only for space roots
  -- Managed names are D4's 255 bytes; external rows keep the host's exact name, which
  -- may be longer in UTF-8 (a 255 UTF-16 unit host name reaches 765 bytes).
  name text NOT NULL CONSTRAINT nodes_name_length
    CHECK (origin = 'external' OR octet_length(name) BETWEEN 1 AND 255),
  name_key text NOT NULL,                            -- NFC + default case fold (D4)
  origin text NOT NULL CHECK (origin IN ('managed','external')),
  mount_id uuid,                                     -- external rows and the mount folder
  ext_path text,                                     -- relative path inside the mount, '/'-joined; '' for the mount folder
  ext_dev bigint, ext_ino bigint, ext_mtime_ns bigint, ext_seen_scan bigint,
  blob_hash bytea CHECK (blob_hash IS NULL OR octet_length(blob_hash) = 32),
  size bigint NOT NULL DEFAULT 0 CHECK (size >= 0),
  media_type text,
  version bigint NOT NULL DEFAULT 1,                 -- bumped on every change of the row; ETag and subjectversion
  content_version bigint NOT NULL DEFAULT 1,         -- bumped on content change; content ETag
  created_at timestamptz NOT NULL DEFAULT now(), created_by uuid,
  modified_at timestamptz NOT NULL DEFAULT now(), modified_by uuid,
  trashed_at timestamptz, trashed_by uuid, trash_parent_id uuid, trash_name text,
  purging boolean NOT NULL DEFAULT false,            -- set when a permanent delete was accepted (D9)
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, parent_id) REFERENCES nodes (household_id, id),
  FOREIGN KEY (household_id, space_id) REFERENCES spaces (household_id, id),
  CONSTRAINT nodes_managed_file_blob CHECK (kind = 'folder' OR origin = 'external' OR blob_hash IS NOT NULL),
  CONSTRAINT nodes_folder_no_blob CHECK (kind = 'file' OR blob_hash IS NULL),
  CONSTRAINT nodes_external_path CHECK ((origin = 'external') = (ext_path IS NOT NULL)),
  CONSTRAINT nodes_external_mount CHECK ((origin = 'external') = (mount_id IS NOT NULL)),
  CONSTRAINT nodes_external_not_trashed CHECK (trashed_at IS NULL OR origin = 'managed'));
CREATE UNIQUE INDEX nodes_name ON nodes (household_id, parent_id, name_key)
  WHERE trashed_at IS NULL AND (origin = 'managed' OR ext_path = '');  -- mount folders live in managed space
CREATE UNIQUE INDEX nodes_ext ON nodes (household_id, mount_id, ext_path) WHERE origin = 'external';
CREATE INDEX nodes_children ON nodes (household_id, parent_id, kind DESC, name_key, id) WHERE trashed_at IS NULL;
CREATE INDEX nodes_trash ON nodes (household_id, space_id, trashed_at) WHERE trashed_at IS NOT NULL;
CREATE INDEX nodes_blob ON nodes (household_id, blob_hash) WHERE blob_hash IS NOT NULL;

CREATE TABLE mounts (
  household_id uuid NOT NULL, id uuid NOT NULL,      -- stube:files:mount:<id>
  config_id text NOT NULL,                           -- key of [modules.files.external_mounts.<id>]
  folder_id uuid NOT NULL,                           -- the node that represents the mount
  state text NOT NULL CHECK (state IN ('scanning','ready','unavailable','removal_held','detaching')),
  root_dev bigint, root_ino bigint,                  -- identity of the root directory at attach
  scan_generation bigint NOT NULL DEFAULT 0,
  held_removals bigint, last_scan_at timestamptz, last_scan jsonb, unavailable_since timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(), created_by uuid NOT NULL,
  PRIMARY KEY (household_id, id), UNIQUE (household_id, config_id));

CREATE TABLE dav_props (
  household_id uuid NOT NULL, node_id uuid NOT NULL, namespace text NOT NULL, name text NOT NULL,
  value text NOT NULL CHECK (octet_length(value) <= 4096),
  PRIMARY KEY (household_id, node_id, namespace, name),
  FOREIGN KEY (household_id, node_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE);

CREATE TABLE dav_locks (
  household_id uuid NOT NULL, token uuid NOT NULL, node_id uuid NOT NULL,
  depth_infinity boolean NOT NULL, account_id uuid NOT NULL, owner_xml text,
  expires_at timestamptz NOT NULL,
  PRIMARY KEY (household_id, token),
  FOREIGN KEY (household_id, node_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE);
CREATE INDEX dav_locks_node ON dav_locks (household_id, node_id);

SELECT core.enable_tenant_isolation(t) FROM unnest(ARRAY[
  'spaces','nodes','mounts','dav_props','dav_locks']::regclass[]) t;
