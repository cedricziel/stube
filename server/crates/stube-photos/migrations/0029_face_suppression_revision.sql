-- photos migration 29: which picture the place of a removed face was in
-- (photo-intelligence design D11).
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.

-- Nothing wrote suppressions before this version, so the table is empty.
ALTER TABLE ml_face_suppressions ADD COLUMN asset_revision bigint NOT NULL;
