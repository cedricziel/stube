-- photos migration 4: each asset and sidecar file records its Files space so XMP
-- pairing and sidecar loading are scoped to one space. Rows from before this migration
-- keep space_id = NULL (unknown scope); pairing and extraction fail closed until a
-- snapshot hydrates the value. Forward-only. Rollback:
--   ALTER TABLE m_photos.assets DROP COLUMN space_id;
--   ALTER TABLE m_photos.sidecar_files DROP COLUMN space_id;
ALTER TABLE m_photos.assets ADD COLUMN space_id uuid;
ALTER TABLE m_photos.sidecar_files ADD COLUMN space_id uuid;
