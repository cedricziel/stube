-- photos migration 28: which faces without a person may still begin a new one
-- (photo-intelligence design D13).
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.

-- Whether a new person was looked for around the face. Whatever changes its vector or takes its
-- person away sets it back to false.
ALTER TABLE ml_faces ADD COLUMN seed_tried boolean NOT NULL DEFAULT false;
CREATE INDEX ml_faces_untried ON ml_faces (household_id, model_key, id)
  WHERE person_id IS NULL AND NOT seed_tried;
