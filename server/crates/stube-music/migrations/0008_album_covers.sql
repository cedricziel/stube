-- music migration 8: the best cover in each folder of an album (music design D6), so that
-- people whose copies lie in different folders each get one they may see.
-- Schema only; the artwork job fills it, and until then an album shows what it showed before.
-- Rollback: an older binary refuses a database with a migration it does not know. Go back by
-- restoring the backup made before the update with the previous image.
CREATE TABLE album_covers (
  household_id uuid NOT NULL, album_id uuid NOT NULL,
  -- The image. Its row in folder_images says where it lies now, also after a move.
  file_id uuid NOT NULL,
  artwork_id uuid NOT NULL,
  PRIMARY KEY (household_id, album_id, file_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE,
  FOREIGN KEY (household_id, file_id) REFERENCES folder_images ON DELETE CASCADE);
CREATE INDEX album_covers_file ON album_covers (household_id, file_id);
CREATE INDEX album_covers_artwork ON album_covers (household_id, artwork_id);
SELECT core.enable_tenant_isolation('album_covers');

-- How the artwork job chose the picture of an album: from a song, or from the images in its
-- folders, which album_covers then has. 'kept' when it left the picture as it was, as for an
-- album in a mounted folder. Null until the job has seen the album.
ALTER TABLE albums ADD COLUMN cover_source text
  CHECK (cover_source IN ('embedded','folder','kept'));
CREATE INDEX albums_cover_unseen ON albums (household_id) WHERE cover_source IS NULL;
