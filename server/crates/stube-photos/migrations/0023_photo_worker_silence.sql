-- photos migration 23: since when the photo worker has not answered (photo-intelligence design
-- D0), so that an admin learns of a worker that is gone and not of one that restarts.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.

-- Null while it answers. `photos.ml-kick` looks every minute.
ALTER TABLE ml_household_state ADD COLUMN worker_silent_since timestamptz;
