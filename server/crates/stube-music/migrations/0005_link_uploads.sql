-- music migration 5: which upload link a track or a folder image came through (music design
-- D6), as Files says in its events. Null when it came through none, and where that is unknown,
-- as for every existing row, so those albums and artists keep what they show.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.
ALTER TABLE tracks ADD COLUMN link_id uuid;
ALTER TABLE folder_images ADD COLUMN link_id uuid;
