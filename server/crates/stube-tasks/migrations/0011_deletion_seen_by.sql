-- Who saw an added list when a task was deleted from it. Who gets the list later does not
-- learn what was in it before. Its owner always sees it. NULL in the household's and the
-- private lists, where nobody comes later by a share, and for what was deleted before this.
-- No existing row is rewritten.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. What changed since the upgrade is lost, so export first.
ALTER TABLE shopping_items ADD COLUMN deletion_seen_by uuid[];
ALTER TABLE chores ADD COLUMN deletion_seen_by uuid[];
