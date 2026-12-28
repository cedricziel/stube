-- photos migration 19: which upload link a photo, a video or an XMP file came through
-- (photos design SA-9), as Files says in its events. Null when it came through none, and
-- where that is unknown, as for every existing row, so those keep their details and pairs.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.
ALTER TABLE assets ADD COLUMN link_id uuid;
ALTER TABLE sidecar_files ADD COLUMN link_id uuid;
