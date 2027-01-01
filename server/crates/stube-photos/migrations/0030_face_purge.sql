-- Set while all faces of a household are being deleted (photo-intelligence design D14). Until
-- the deletion has ended, no face is looked for, also when the household wants it again.
--
-- Rollback: restore the backup made before the upgrade; a server from before does not start on
-- this schema. The backup holds all faces, people and names again, so a household that had them
-- deleted since must ask for that once more.
ALTER TABLE ml_face_household_state ADD COLUMN purging boolean NOT NULL DEFAULT false;
