-- photos migration 18: which sidecars only fill gaps (photos-library-import). An XMP file with
-- the `stube:supplement` mark ranks after every other one of its photo.
-- `supplement_version` is the content version in which `photos.extract` read the mark, so a
-- file that an editor rewrote counts as unmarked until it is read again.
-- Schema only; existing rows stay unmarked until their photo is extracted again.
-- Forward-only; rollback:
--   ALTER TABLE m_photos.sidecar_files DROP COLUMN supplement_version;
ALTER TABLE sidecar_files ADD COLUMN supplement_version bigint;
