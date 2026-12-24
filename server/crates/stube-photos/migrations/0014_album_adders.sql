-- photos migration 14: two people who hold the same photo can each add it to a shared album
-- (photos-album-contributors 1.1). `added_by` joins the key; no row is written or deleted.
-- Forward-only; rollback, after removing the `contributor` shares:
--   DELETE FROM m_photos.album_items i USING m_photos.albums a
--    WHERE a.household_id = i.household_id AND a.id = i.album_id AND i.added_by <> a.owner_account;
--   ALTER TABLE m_photos.album_items DROP CONSTRAINT album_items_pkey,
--     ADD PRIMARY KEY (household_id, album_id, asset_id);
--   DROP INDEX m_photos.album_items_by_adder;
ALTER TABLE album_items DROP CONSTRAINT album_items_pkey,
  ADD PRIMARY KEY (household_id, album_id, asset_id, added_by);
CREATE INDEX album_items_by_adder ON album_items (household_id, added_by);
