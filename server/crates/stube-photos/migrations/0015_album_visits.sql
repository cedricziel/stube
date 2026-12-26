-- photos migration 15: when each person last looked at an album, so that what others added
-- since can be marked (photos-album-new-markers 1.1). Forward-only; rollback:
--   DROP TABLE m_photos.album_visits;
CREATE TABLE album_visits (
  household_id uuid NOT NULL,
  account_id uuid NOT NULL,
  album_id uuid NOT NULL,
  looked_at timestamptz NOT NULL,
  PRIMARY KEY (household_id, account_id, album_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE);
CREATE INDEX album_visits_by_album ON album_visits (household_id, album_id);
SELECT core.enable_tenant_isolation('album_visits');
