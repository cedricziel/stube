-- photos migration 13: albums left behind by an owner who left (family albums 2.4).
-- `left_album_photos` is what the album showed when its owner left; it shows nothing else
-- until they are back. Forward-only; rollback:
--   DROP TABLE m_photos.left_album_photos, m_photos.left_albums;
CREATE TABLE left_albums (
  household_id uuid NOT NULL,
  album_id uuid NOT NULL,
  left_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, album_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE);
SELECT core.enable_tenant_isolation('left_albums');

CREATE TABLE left_album_photos (
  household_id uuid NOT NULL,
  album_id uuid NOT NULL,
  asset_id uuid NOT NULL,
  PRIMARY KEY (household_id, album_id, asset_id),
  FOREIGN KEY (household_id, album_id) REFERENCES left_albums ON DELETE CASCADE,
  FOREIGN KEY (household_id, asset_id) REFERENCES assets (household_id, id)
    ON DELETE CASCADE);
CREATE INDEX left_album_photos_by_asset ON left_album_photos (household_id, asset_id);
SELECT core.enable_tenant_isolation('left_album_photos');
