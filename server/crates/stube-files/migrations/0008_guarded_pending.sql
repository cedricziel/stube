-- Rollback: pause writes, finish outstanding guarded creations, then drop
-- guarded_pending before returning to the earlier Files binary.
ALTER TABLE nodes ADD COLUMN guarded_pending boolean NOT NULL DEFAULT false;
