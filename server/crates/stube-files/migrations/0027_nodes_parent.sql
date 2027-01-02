-- files migration 27: the index that deleting nodes needs. `nodes_children` leaves out
-- trashed rows, so the check of the foreign key `parent_id` could not use it and read
-- every row of the household for each row deleted. Building it takes well under a second
-- for 200,000 nodes. Rollback (R23): `DROP INDEX nodes_parent;`.
CREATE INDEX nodes_parent ON nodes (household_id, parent_id) WHERE parent_id IS NOT NULL;
