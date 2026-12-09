-- files migration 3 (files design D14, task 27.3): remember which directory an attachment's
-- held removals belong to, and whether an admin accepted its root as it is. Forward-only;
-- the rollback is `ALTER TABLE mounts DROP COLUMN held_scope, DROP COLUMN root_accepted`.
ALTER TABLE mounts ADD COLUMN held_scope text;
ALTER TABLE mounts ADD COLUMN root_accepted boolean NOT NULL DEFAULT false;
