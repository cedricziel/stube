-- photos migration 27: which faces the grouping still has to look at (photo-intelligence
-- design D13).
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.

-- Whether the face was compared with the others since it was found or got its person. Whatever
-- changes the vector or the person of a face sets it back to false.
ALTER TABLE ml_faces ADD COLUMN settled boolean NOT NULL DEFAULT false;
CREATE INDEX ml_faces_unsettled ON ml_faces (household_id, model_key, id) WHERE NOT settled;
