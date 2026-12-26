-- core/db migration 9: what became of the last backup (distribution task 37.1), so that
-- the server can tell an instance admin how old the last good one is without any access
-- to the backup destination.
-- Rollback (R23): restore the pre-upgrade backup and the previous binary; the row only
-- describes backup runs.
CREATE TABLE backup_status (
  only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
  last_attempt_at timestamptz NOT NULL,
  last_success_at timestamptz,
  last_outcome text NOT NULL CHECK (last_outcome IN ('ok', 'full', 'failed'))
);
SELECT core.enable_instance_scope('backup_status', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
