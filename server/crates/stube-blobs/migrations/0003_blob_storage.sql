-- Which storage holds this server's blobs: the id its marker file carries. Without the
-- marker, or with another id, the disk is not mounted or is a different one, and uploads
-- wait.
-- Rollback: restore the backup taken before the upgrade and run the previous binary; the
-- marker file it leaves in the storage is ignored there.
CREATE TABLE core.blob_storage (
  only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
  id       uuid NOT NULL
);
SELECT core.enable_instance_scope('core.blob_storage', ARRAY['SELECT', 'INSERT', 'UPDATE']);
