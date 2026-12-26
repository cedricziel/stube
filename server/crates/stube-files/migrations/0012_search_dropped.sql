-- files migration 12: Mac helper files leave search (files-search-skip-helper-files).
-- `._*` (AppleDouble) and `.DS_Store` files are not indexed. The cleanup job removes the
-- search documents of those already indexed once and marks the node `search_dropped`; the
-- partial index holds only helper nodes it has not handled, so the job finds them without
-- reading the table. Existing rows are `false`. Rollback: drop the index and the column;
-- helper files then stay unindexed, and a reindex does not bring them back.
ALTER TABLE nodes ADD COLUMN search_dropped boolean NOT NULL DEFAULT false;

CREATE INDEX nodes_search_helper_todo ON nodes (household_id, id)
  WHERE NOT search_dropped AND (name = '.DS_Store' OR left(name, 2) = '._');
