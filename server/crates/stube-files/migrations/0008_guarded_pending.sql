-- NULL for ordinary creations, zero while awaiting publication, then the
-- metadata version published by the guarded creation.
-- Rollback: pause writes, finish outstanding guarded creations, then drop
-- guarded_version before returning to the earlier Files binary.
ALTER TABLE nodes ADD COLUMN guarded_version bigint CHECK (guarded_version >= 0);
