-- Rollback: pause writes, back up, release files/history references and drop
-- previous_versions before starting the previous binary.
CREATE TABLE previous_versions (
  household_id uuid NOT NULL,
  file_id uuid NOT NULL,
  account_id uuid NOT NULL,
  content_version bigint NOT NULL,
  replaced_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  size bigint NOT NULL CHECK (size >= 0),
  media_type text,
  blob_hash bytea NOT NULL CHECK (octet_length(blob_hash) = 32),
  PRIMARY KEY (household_id, file_id),
  FOREIGN KEY (household_id, file_id) REFERENCES nodes (household_id, id)
);
CREATE INDEX previous_owner ON previous_versions (household_id, account_id);
SELECT core.enable_tenant_isolation('previous_versions'::regclass);

-- Preserve the creator's explicit type until settlement, even if another
-- save arrives first. Rollback also drops this nullable column.
ALTER TABLE nodes ADD COLUMN pending_media_type text;
