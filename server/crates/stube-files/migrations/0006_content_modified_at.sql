-- Until the first edit, the stored node mtime is the best available content
-- timestamp for existing files. Capture it before a metadata edit overwrites it.
-- Rollback: drop the trigger, then its function and the content_modified_at column.
ALTER TABLE nodes ADD COLUMN content_modified_at timestamptz;

CREATE FUNCTION track_content_modified_at() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.blob_hash IS DISTINCT FROM OLD.blob_hash THEN
    NEW.content_modified_at := GREATEST(clock_timestamp(),
      COALESCE(OLD.content_modified_at, OLD.modified_at) + interval '1 microsecond');
  ELSE
    NEW.content_modified_at := OLD.modified_at;
  END IF;
  RETURN NEW;
END;
$$;

CREATE TRIGGER track_content_modified_at BEFORE UPDATE OF modified_at, blob_hash ON nodes
  FOR EACH ROW WHEN (NEW.origin = 'managed' AND NEW.kind = 'file' AND
    (OLD.content_modified_at IS NULL OR NEW.blob_hash IS DISTINCT FROM OLD.blob_hash))
  EXECUTE FUNCTION track_content_modified_at();
