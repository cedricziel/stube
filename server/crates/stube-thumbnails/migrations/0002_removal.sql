-- core/thumbnails migration 2: a preview leaves with its file's content (change
-- shared-thumbnails, design D6). Schema only: no existing row is touched. Rolling back
-- restores the snapshot taken before the update.
--
-- A trigger, so that every way a reference goes away, now or later, takes the preview with
-- it in the same transaction.

CREATE FUNCTION core.thumbnails_follow_reference() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
  preview record;
BEGIN
  FOR preview IN
    DELETE FROM core.thumbnails
    WHERE household_id = OLD.household_id AND owner_module = OLD.owner_module
      AND owner_type = OLD.owner_type AND owner_id = OLD.owner_id
      AND source_hash = OLD.hash
    RETURNING id, thumb_hash
  LOOP
    -- Images can be shared, and their sources differ: take the blob's row first, as a
    -- release does, so that of two removals the later one sees the earlier one's.
    PERFORM 1 FROM core.blobs
    WHERE household_id = OLD.household_id AND hash = preview.thumb_hash
    FOR UPDATE;
    -- The preview's own reference: no account pays for it, so there is no charge to end.
    DELETE FROM core.blob_refs
    WHERE household_id = OLD.household_id AND hash = preview.thumb_hash
      AND owner_module = 'core' AND owner_type = 'thumbnail' AND owner_id = preview.id;
    UPDATE core.blobs b SET unreferenced_since = now()
    WHERE b.household_id = OLD.household_id AND b.hash = preview.thumb_hash
      AND b.unreferenced_since IS NULL
      AND NOT EXISTS (SELECT 1 FROM core.blob_refs r
                      WHERE r.household_id = b.household_id AND r.hash = b.hash);
  END LOOP;
  RETURN NULL;
END;
$$;

CREATE TRIGGER thumbnails_follow_reference AFTER DELETE ON core.blob_refs
  FOR EACH ROW EXECUTE FUNCTION core.thumbnails_follow_reference();
