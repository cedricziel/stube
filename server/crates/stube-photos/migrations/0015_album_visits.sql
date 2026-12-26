-- photos migration 15: when each person last looked at an album, so that what others added
-- since can be marked (photos-album-new-markers 1.1). `first_shown_at` is when the album first
-- passed a photo on: null until then, and the epoch for photos from before this migration, so
-- none of those turns new. Forward-only; rollback:
--   DROP TABLE m_photos.album_visits;
--   ALTER TABLE m_photos.album_items DROP COLUMN first_shown_at;
ALTER TABLE album_items ADD COLUMN first_shown_at timestamptz DEFAULT 'epoch';
ALTER TABLE album_items ALTER COLUMN first_shown_at DROP DEFAULT;
CREATE TABLE album_visits (
  household_id uuid NOT NULL,
  account_id uuid NOT NULL,
  album_id uuid NOT NULL,
  looked_at timestamptz NOT NULL,
  PRIMARY KEY (household_id, account_id, album_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE);
CREATE INDEX album_visits_by_album ON album_visits (household_id, album_id);
SELECT core.enable_tenant_isolation('album_visits');
