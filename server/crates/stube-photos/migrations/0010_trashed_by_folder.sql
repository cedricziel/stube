-- photos migration 10: an asset trashed by a folder trash records the folder's id, so a
-- folder restore revives only the rows that folder trashed (not rows trashed on their own
-- or by a nested folder). Rows trashed before this migration keep NULL (unknown) and fail
-- closed: a folder restore never revives them; the per-file restore does. No default, no
-- backfill, no index. Forward-only; rollback, with no data fix-up:
--   ALTER TABLE m_photos.assets DROP COLUMN trashed_by_folder;
ALTER TABLE m_photos.assets ADD COLUMN trashed_by_folder uuid;
