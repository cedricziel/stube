-- files migration 15: the words recognized on the pages of a scanned PDF, per household and
-- content hash. Derived and rebuildable: the recurring job `files.scan-text` fills it from
-- the `no-text` rows of `content_text`, and turning reading off erases the text. Apart from
-- `content_text` so that the two readers keep their own versions. Nothing is shared across
-- households.
-- Rollback: the migration only adds a table, but an older binary refuses a database with a
-- migration it does not know. Go back by restoring the backup made before the update with
-- the previous image, as for migration 13. The text is read again after the next update.
CREATE TABLE scan_text (
  household_id uuid NOT NULL,
  blob_hash bytea NOT NULL CHECK (octet_length(blob_hash) = 32),
  status text NOT NULL CHECK (status IN ('read', 'partial', 'no-words', 'protected', 'failed', 'later', 'off')),
  reader_version smallint NOT NULL CHECK (reader_version > 0),
  -- How often the text changed. It is part of the search revision of the file's document,
  -- so it never falls while the row lives.
  step integer NOT NULL DEFAULT 0 CHECK (step BETWEEN 0 AND 1007),
  text text NOT NULL DEFAULT ''
    CHECK (octet_length(text) <= 262144 AND (status IN ('read', 'partial') OR text = '')),
  read_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  -- Set while the file waits to be read again, after the storage could not give it or the
  -- machine kept refusing to run it. An older row keeps its status and text.
  retry_after timestamptz,
  PRIMARY KEY (household_id, blob_hash)
);
SELECT core.enable_tenant_isolation('scan_text'::regclass);
