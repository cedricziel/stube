-- Every displaced save of a Markdown note. Each row's blob is referenced by the
-- object files/history/<id>; owner_account is the Home owner it was displaced
-- from, or NULL in a shared space. space_id is the space it was saved in: a
-- shared space's version is shown only while the note is there. Rollback: stop
-- writes, restore the backup taken before the upgrade and run the previous binary.
CREATE TABLE note_versions (
  household_id uuid NOT NULL,
  id uuid NOT NULL,
  file_id uuid NOT NULL,
  space_id uuid NOT NULL,
  owner_account uuid,
  content_version bigint NOT NULL,
  saved_at timestamptz,
  saved_by uuid,
  replaced_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  size bigint NOT NULL CHECK (size >= 0),
  media_type text,
  blob_hash bytea NOT NULL CHECK (octet_length(blob_hash) = 32),
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, file_id) REFERENCES nodes (household_id, id)
);
CREATE UNIQUE INDEX note_versions_file ON note_versions (household_id, file_id, content_version DESC);
SELECT core.enable_tenant_isolation('note_versions'::regclass);

-- modified_by also changes on rename and move; a version names who wrote its bytes.
ALTER TABLE nodes ADD COLUMN content_modified_by uuid;

CREATE FUNCTION track_content_modified_by() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    NEW.content_modified_by := coalesce(NEW.modified_by, NEW.created_by);
  ELSIF NEW.blob_hash IS DISTINCT FROM OLD.blob_hash THEN
    NEW.content_modified_by := NEW.modified_by;
  END IF;
  RETURN NEW;
END;
$$;

CREATE TRIGGER track_content_modified_by BEFORE INSERT OR UPDATE OF blob_hash ON nodes
  FOR EACH ROW WHEN (NEW.origin = 'managed' AND NEW.kind = 'file')
  EXECUTE FUNCTION track_content_modified_by();
