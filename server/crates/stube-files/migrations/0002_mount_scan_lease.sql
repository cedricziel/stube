-- files migration 2 (files design D14, task 27.1): one scan attempt per attachment at a
-- time. Forward-only; the rollback is `ALTER TABLE mounts DROP COLUMN scan_lease_until`.
ALTER TABLE mounts ADD COLUMN scan_lease_until timestamptz;
