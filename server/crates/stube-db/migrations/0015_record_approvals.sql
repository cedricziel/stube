-- core/db migration 15: private generation approvals, execution identities and
-- approval-stamped crossing receipts (household-workflows D7, D8).
-- Rollback (uninstall): stop the server and every worker, disable comparison
-- approvals, then run core/authz 0008's block first and this block together in
-- one transaction. It deletes only the core/db 15 migration record. Previous
-- binaries ignore the new tables and column; restore the pre-upgrade backup
-- and start the previous binary instead if approvals or executions must be
-- retained.
-- ROLLBACK SQL BEGIN
-- DROP TRIGGER record_comparisons_clear_approvals ON core.record_comparisons;
-- DROP TRIGGER record_crossings_stamp_approval ON core.record_crossings;
-- DROP FUNCTION core.record_comparisons_clear_approvals();
-- DROP FUNCTION core.record_crossings_stamp_approval();
-- DROP TABLE core.record_executions;
-- DROP TABLE core.record_approvals;
-- ALTER TABLE core.record_crossings DROP COLUMN approval_id;
-- DELETE FROM core.schema_migrations
--  WHERE source = 'core/db' AND version = 15;
-- ROLLBACK SQL END
CREATE TABLE core.record_approvals (
  household_id uuid NOT NULL,
  binding_id uuid NOT NULL,
  approval_id uuid NOT NULL,
  rule text NOT NULL,
  generation bigint NOT NULL CHECK (generation > 0),
  module text NOT NULL,
  collection_id uuid NOT NULL,
  row_id uuid NOT NULL,
  stock_field_id uuid NOT NULL,
  minimum_field_id uuid NOT NULL,
  creator_id uuid NOT NULL,
  consumer text NOT NULL,
  tuple_id uuid,
  approved_scopes text[] NOT NULL CHECK (cardinality(approved_scopes) > 0),
  action text NOT NULL,
  target text NOT NULL,
  input jsonb NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, binding_id),
  FOREIGN KEY (household_id, binding_id)
    REFERENCES core.record_comparisons (household_id, binding_id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('core.record_approvals');

CREATE TABLE core.record_executions (
  household_id uuid NOT NULL,
  execution_key uuid NOT NULL,
  binding_id uuid NOT NULL,
  rule text NOT NULL,
  generation bigint NOT NULL CHECK (generation > 0),
  module text NOT NULL,
  row_id uuid NOT NULL,
  revision bigint NOT NULL CHECK (revision > 0),
  action text NOT NULL,
  event_id uuid NOT NULL,
  approval_id uuid NOT NULL,
  job_id uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, execution_key),
  UNIQUE (household_id, rule, generation, row_id, revision, action),
  UNIQUE (household_id, job_id)
);
SELECT core.enable_tenant_isolation('core.record_executions');

ALTER TABLE core.record_crossings ADD COLUMN approval_id uuid;

-- A changed binding, source, creator or consumer ends its approval generation.
CREATE FUNCTION core.record_comparisons_clear_approvals() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.generation IS DISTINCT FROM NEW.generation
     OR OLD.module IS DISTINCT FROM NEW.module
     OR OLD.collection_id IS DISTINCT FROM NEW.collection_id
     OR OLD.row_id IS DISTINCT FROM NEW.row_id
     OR OLD.stock_field_id IS DISTINCT FROM NEW.stock_field_id
     OR OLD.minimum_field_id IS DISTINCT FROM NEW.minimum_field_id
     OR OLD.creator_id IS DISTINCT FROM NEW.creator_id
     OR OLD.consumer IS DISTINCT FROM NEW.consumer THEN
    DELETE FROM core.record_approvals
      WHERE household_id = OLD.household_id AND binding_id = OLD.binding_id;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER record_comparisons_clear_approvals AFTER UPDATE ON core.record_comparisons
  FOR EACH ROW EXECUTE FUNCTION core.record_comparisons_clear_approvals();

-- Only crossings committed while an approval exists carry its id; later consent
-- never claims earlier receipts.
CREATE FUNCTION core.record_crossings_stamp_approval() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  SELECT a.approval_id INTO NEW.approval_id
    FROM core.record_approvals a
   WHERE a.household_id = NEW.household_id
     AND a.binding_id = NEW.binding_id
     AND a.generation = NEW.generation;
  RETURN NEW;
END $$;
CREATE TRIGGER record_crossings_stamp_approval BEFORE INSERT ON core.record_crossings
  FOR EACH ROW EXECUTE FUNCTION core.record_crossings_stamp_approval();
