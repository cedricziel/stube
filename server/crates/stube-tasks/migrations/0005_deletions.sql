-- Rollback: restore the pre-upgrade backup and start the previous binary, which does
-- not know these marks and would show deleted rows again.
ALTER TABLE shopping_items ADD COLUMN deleted_at timestamptz, ADD COLUMN deletion_id uuid;
ALTER TABLE chores ADD COLUMN deleted_at timestamptz, ADD COLUMN deletion_id uuid;
CREATE INDEX shopping_by_deletion ON shopping_items (household_id, deletion_id);
CREATE INDEX chores_by_deletion ON chores (household_id, deletion_id);
