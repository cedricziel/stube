-- Rollback: DROP INDEX dav_locks_one_per_node;
CREATE UNIQUE INDEX dav_locks_one_per_node ON dav_locks (household_id, node_id);
