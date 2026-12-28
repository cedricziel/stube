-- photos migration 18: which sidecars only fill gaps, and which an account wrote
-- (photos-library-import). An XMP file that an account wrote without the `stube:supplement`
-- mark ranks before one with it.
-- `supplement_version` is the content version in which `photos.extract` read the mark, so a
-- file that an editor rewrote counts as unmarked until it is read again.
-- `by_account` is false for what came through an upload link and where the writer is unknown,
-- as for every existing row. Those keep the order by name.
-- Schema only; existing rows stay unmarked until their photo is extracted again.
-- Rollback: the migration only adds columns, but an older binary refuses a database with a
-- migration it does not know. Go back by restoring the backup made before the update with
-- the previous image.
ALTER TABLE sidecar_files ADD COLUMN supplement_version bigint;
ALTER TABLE sidecar_files ADD COLUMN by_account boolean NOT NULL DEFAULT false;
