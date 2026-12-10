-- A NULL target marks an accepted source that a worker has not copied yet.
-- Rollback: stop copy workers, delete pending rows, then restore NOT NULL on target_id.
ALTER TABLE copy_nodes ALTER COLUMN target_id DROP NOT NULL;
