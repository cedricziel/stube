-- Rollback: disable contact and transfers, reconcile pending stops, then drop sync_pairings.
CREATE TABLE sync_pairings (
  household_id uuid NOT NULL,
  folder_id uuid NOT NULL,
  account_id uuid NOT NULL,
  pairing_id uuid NOT NULL,
  label text NOT NULL CHECK (label IN ('home', 'work', 'travel', 'shared', 'other')),
  state text NOT NULL DEFAULT 'reported' CHECK (state IN ('reported', 'stop_requested', 'stopped')),
  received_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (household_id, folder_id, account_id, pairing_id),
  FOREIGN KEY (household_id, folder_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('sync_pairings'::regclass);
