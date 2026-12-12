-- photos migration 8: a photo has at most one motion clip, and deleting a still ends its
-- clip's pairing. `motion_of` is set on the video and names its photo. The unique index covers
-- the motion read's lookup (its predicate is a superset of 0006's), so that index goes.
-- No row is rewritten: nothing writes `motion_of` yet. Forward-only; the rollback drops the
-- constraint and the unique index and recreates `assets_motion_of` as in migration 6.
DROP INDEX assets_motion_of;
CREATE UNIQUE INDEX assets_motion_of_unique ON assets (household_id, motion_of)
  WHERE motion_of IS NOT NULL;
ALTER TABLE assets ADD CONSTRAINT assets_motion_of_fk
  FOREIGN KEY (household_id, motion_of) REFERENCES assets (household_id, id)
  ON DELETE SET NULL (motion_of);
