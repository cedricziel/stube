-- photos migration 16: the place of a photo is found by the server from its coordinates
-- (photos-search-places). `place_geoname` is the GeoNames id of the place that named it,
-- `place_version` the version of the place data and rules the place was found with (0: not
-- yet), so that a later release can find the places again exactly where an older version did.
-- The index serves the backfill: the photos with coordinates that an older version filled.
-- Schema only; the places are filled by `photos.extract` and `photos.geocode-backfill`.
-- Forward-only; rollback:
--   DROP INDEX m_photos.assets_place_pending;
--   ALTER TABLE m_photos.assets DROP COLUMN place_version, DROP COLUMN place_geoname;
ALTER TABLE assets ADD COLUMN place_geoname integer;
ALTER TABLE assets ADD COLUMN place_version smallint NOT NULL DEFAULT 0;
CREATE INDEX assets_place_pending ON assets (household_id, place_version, id)
  WHERE latitude IS NOT NULL;
