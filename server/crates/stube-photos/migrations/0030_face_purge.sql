-- Set while all faces of a household are being deleted (photo-intelligence design D14). Until
-- the deletion has ended, no face is looked for, also when the household wants it again.
--
-- Rollback: a server from before leaves the column alone. It does not go on with a deletion
-- that was under way, so ask for that again.
ALTER TABLE ml_face_household_state ADD COLUMN purging boolean NOT NULL DEFAULT false;
