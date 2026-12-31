-- When somebody became the owner of a list whose owner was gone. What was deleted before stays
-- unknown to them, unless they saw the list then. No existing row is rewritten.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. What changed since the upgrade is lost, so export first.
ALTER TABLE lists ADD COLUMN taken_over_at timestamptz;
