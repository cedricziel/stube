-- Rollback: disable Workflows subscriptions and drain workers, then run the
-- rollback SQL in one transaction. The previous binary refuses to start while
-- version 3 is recorded. Restore the pre-upgrade backup first if the recorded
-- uncertainty must be retained.
-- ROLLBACK SQL BEGIN
-- ALTER TABLE m_workflows.runs DROP COLUMN uncertain;
-- DELETE FROM core.schema_migrations
--  WHERE source = 'm_workflows' AND version = 3;
-- ROLLBACK SQL END
ALTER TABLE runs ADD COLUMN uncertain boolean NOT NULL DEFAULT false;
