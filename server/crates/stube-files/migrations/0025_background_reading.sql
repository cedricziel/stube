-- Files migration 25 (files task 46.3): whether apps such as Music may read a mounted folder
-- in the background, to find titles and artists. On for mounts that exist already.
-- Rollback: ALTER TABLE mounts DROP COLUMN background_reading.
ALTER TABLE mounts ADD COLUMN background_reading boolean NOT NULL DEFAULT true;
