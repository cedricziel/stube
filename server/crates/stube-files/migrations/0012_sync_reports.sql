-- Rollback: stop reports, drop sync_reports and restore the previous binary.
CREATE TABLE sync_reports (
  household_id uuid NOT NULL,
  folder_id uuid NOT NULL,
  account_id uuid NOT NULL,
  state text NOT NULL CHECK (state IN ('checked', 'pending', 'conflict', 'disconnected')),
  received_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (household_id, folder_id, account_id),
  FOREIGN KEY (household_id, folder_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('sync_reports'::regclass);
