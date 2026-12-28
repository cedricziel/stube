-- Rollback: restore the pre-upgrade backup and start the previous binary.
ALTER TABLE lists ADD COLUMN deleted_at timestamptz;
