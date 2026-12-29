-- Who sent a letter, when, and how much, written by a person. A row says that the file is
-- paperwork; each value may be missing. amount_minor counts the smallest unit of the
-- currency: 8420 EUR is 84.20. Rollback: drop paperwork and run the previous binary; no
-- file depends on it, and the values written since are lost.
CREATE TABLE paperwork (
  household_id uuid NOT NULL,
  node_id uuid NOT NULL,
  supplier text CHECK (char_length(supplier) BETWEEN 1 AND 200),
  document_date date,
  amount_minor bigint,
  currency text CHECK (currency ~ '^[A-Z]{3}$'),
  PRIMARY KEY (household_id, node_id),
  FOREIGN KEY (household_id, node_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE,
  CHECK ((amount_minor IS NULL) = (currency IS NULL))
);
SELECT core.enable_tenant_isolation('paperwork'::regclass);
