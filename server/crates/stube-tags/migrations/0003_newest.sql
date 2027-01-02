-- core/tags migration 3: reads what has a tag, the newest first (object-tags design D7).
-- To go back, restore the backup made before the upgrade with the previous image.

CREATE INDEX tag_items_newest
  ON core.tag_items (household_id, tag_id, added_at DESC, subject DESC);
