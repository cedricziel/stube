-- Files migration 24 (files task 24.3): why a background copy left out an accepted file of
-- a mounted folder. The finished copy names these files and deletes their rows.
-- Rollback: ALTER TABLE copy_nodes DROP COLUMN skipped.
ALTER TABLE copy_nodes ADD COLUMN skipped text
  CHECK (skipped IN ('unreadable', 'no-room'));
