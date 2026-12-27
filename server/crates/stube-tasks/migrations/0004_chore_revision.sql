-- Rollback: restore the pre-upgrade backup and start the previous binary.
ALTER TABLE chores ADD COLUMN revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0);
