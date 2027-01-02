-- core/tags migration 4: a tag on a photo is on its file (object-tags design D4).
-- To go back, restore the backup made before the upgrade with the previous image.

-- The object that got the tag, when that is not `subject` but made from it.
ALTER TABLE core.tag_items ADD COLUMN shown_as text;
