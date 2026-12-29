-- The folders that open as notebooks in Notes. A row says only that; the name, the
-- place and the people are the folder's. Rollback: drop notebooks and run the
-- previous binary; no file depends on it.
CREATE TABLE notebooks (
  household_id uuid NOT NULL,
  folder_id uuid NOT NULL,
  created_by uuid,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (household_id, folder_id),
  FOREIGN KEY (household_id, folder_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('notebooks'::regclass);
