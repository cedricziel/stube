-- photos migration 11: which photos of an album carry an `in_album` authorization tuple, so
-- the curation check writes and removes only what changed. Forward-only; rollback, after
-- removing the `photos/asset#in_album` tuples:
--   DROP TABLE m_photos.album_grants;
CREATE TABLE album_grants (
  household_id uuid NOT NULL,
  album_id uuid NOT NULL,
  asset_id uuid NOT NULL,
  PRIMARY KEY (household_id, album_id, asset_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE,
  FOREIGN KEY (household_id, asset_id) REFERENCES assets (household_id, id)
    ON DELETE CASCADE);
CREATE INDEX album_grants_by_asset ON album_grants (household_id, asset_id);
SELECT core.enable_tenant_isolation('album_grants');
