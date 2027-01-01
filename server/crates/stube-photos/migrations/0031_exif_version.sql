-- photos migration 31: `exif_version` is the version of the rules the camera data of a photo was
-- read with (0: from before HEIC and AVIF files without the `Exif` marker were read), so that
-- those are read again once. The index serves that: the photos whose date came from no metadata.
-- `exif_failed_at` is when a file could first not be read for that: after a day it is tried once a
-- day. Schema only; `photos.extract` and `photos.reread` fill it. Forward-only; rollback:
--   DROP INDEX m_photos.assets_reread;
--   ALTER TABLE m_photos.assets DROP COLUMN exif_version, DROP COLUMN exif_failed_at;
ALTER TABLE assets ADD COLUMN exif_version smallint NOT NULL DEFAULT 0,
  ADD COLUMN exif_failed_at timestamptz;
CREATE INDEX assets_reread ON assets (household_id, id)
  WHERE exif_version = 0 AND kind = 'photo' AND taken_source IN ('file-name', 'file-time');
