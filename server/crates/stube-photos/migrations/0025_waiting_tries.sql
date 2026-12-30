-- photos migration 25: how often a photo that stayed `pending` was queued again (photos SA-13).
-- `photos.waiting-check` stops after three tries; new content and a finished photo start over.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.
ALTER TABLE assets ADD COLUMN waiting_tries smallint NOT NULL DEFAULT 0;
