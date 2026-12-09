-- Files migration 4 (files task 10.4): keep the source-to-copy mapping for each large
-- tree job, so retries distinguish copied nodes from caller-created matching names.
-- Rollback: DROP TABLE copy_nodes.
CREATE TABLE copy_nodes (
  household_id uuid NOT NULL,
  target_root uuid NOT NULL,
  source_id uuid NOT NULL,
  target_id uuid NOT NULL,
  PRIMARY KEY (household_id, target_root, source_id),
  UNIQUE (household_id, target_root, target_id),
  FOREIGN KEY (household_id, target_root) REFERENCES nodes (household_id, id) ON DELETE CASCADE,
  FOREIGN KEY (household_id, source_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE,
  FOREIGN KEY (household_id, target_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('copy_nodes'::regclass);
