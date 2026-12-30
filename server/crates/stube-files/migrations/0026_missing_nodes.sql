-- Files migration 26 (files task 46.6): files and folders of a mount that a scan no longer
-- found on the disk. They leave `nodes`, so that nothing shows them, and wait here for thirty
-- days: one that is back at its path keeps its id, and with it what other modules know of it.
-- Rollback: DROP TABLE missing_nodes; the previous binary ignores it, and files that wait then
-- get a new id when they come back.
CREATE TABLE missing_nodes (
  household_id uuid NOT NULL, id uuid NOT NULL,
  mount_id uuid NOT NULL,
  kind text NOT NULL CHECK (kind IN ('folder','file')),
  parent_id uuid NOT NULL,
  ext_path text NOT NULL CHECK (ext_path <> ''),
  ext_dev bigint, ext_ino bigint, ext_mtime_ns bigint,
  size bigint NOT NULL CHECK (size >= 0),
  media_type text,
  version bigint NOT NULL, content_version bigint NOT NULL,
  created_at timestamptz NOT NULL,
  missing_since timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, mount_id) REFERENCES mounts (household_id, id));
CREATE INDEX missing_nodes_path ON missing_nodes (household_id, mount_id, ext_path);
CREATE INDEX missing_nodes_since ON missing_nodes (household_id, missing_since);
SELECT core.enable_tenant_isolation('missing_nodes'::regclass);
