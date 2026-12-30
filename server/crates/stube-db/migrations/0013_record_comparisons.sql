-- core/db migration 13: host-owned Records comparison bindings and private
-- crossing receipts for household workflows (household-workflows D2, D5).
-- Rollback: disable Workflows subscriptions and drain workers, then
-- `DROP TABLE core.record_crossings; DROP TABLE core.record_comparisons;`.
-- The previous binary neither reads nor writes them; restore the pre-upgrade
-- backup first if bindings or receipts must be retained.
CREATE TABLE record_comparisons (
  household_id uuid NOT NULL,
  binding_id uuid NOT NULL,
  generation bigint NOT NULL CHECK (generation > 0),
  module text NOT NULL,
  collection_id uuid,
  row_id uuid,
  stock_field_id uuid,
  minimum_field_id uuid,
  creator_id uuid NOT NULL,
  PRIMARY KEY (household_id, binding_id),
  CHECK (num_nonnulls(collection_id, row_id, stock_field_id, minimum_field_id) IN (0, 4)),
  CHECK (stock_field_id <> minimum_field_id),
  FOREIGN KEY (household_id, module, collection_id)
    REFERENCES record_collections (household_id, module, id) ON DELETE CASCADE,
  FOREIGN KEY (household_id, module, row_id)
    REFERENCES record_rows (household_id, module, id) ON DELETE CASCADE,
  FOREIGN KEY (household_id, module, collection_id, stock_field_id)
    REFERENCES record_fields (household_id, module, collection_id, id) ON DELETE CASCADE,
  FOREIGN KEY (household_id, module, collection_id, minimum_field_id)
    REFERENCES record_fields (household_id, module, collection_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('record_comparisons');
CREATE INDEX record_comparisons_row ON record_comparisons (household_id, module, row_id);

CREATE TABLE record_crossings (
  household_id uuid NOT NULL,
  binding_id uuid NOT NULL,
  generation bigint NOT NULL CHECK (generation > 0),
  event_id uuid NOT NULL,
  module text NOT NULL,
  row_id uuid NOT NULL,
  revision bigint NOT NULL CHECK (revision > 0),
  PRIMARY KEY (household_id, binding_id, event_id),
  FOREIGN KEY (household_id, binding_id)
    REFERENCES record_comparisons (household_id, binding_id) ON DELETE CASCADE,
  FOREIGN KEY (household_id, module, row_id)
    REFERENCES record_rows (household_id, module, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('record_crossings');
CREATE INDEX record_crossings_binding ON record_crossings (household_id, binding_id, revision);
CREATE INDEX record_crossings_event ON record_crossings (household_id, event_id);
CREATE INDEX record_crossings_row ON record_crossings (household_id, module, row_id);
