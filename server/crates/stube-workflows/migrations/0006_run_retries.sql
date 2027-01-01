-- Rollback: disable Workflows subscriptions and drain workers, then run the
-- rollback SQL in one transaction. The previous binary refuses to start while
-- version 6 is recorded. The rollback drops these values; to keep the Job IDs,
-- retry counts or refused marks, take a backup after disabling and draining and
-- before the rollback SQL.
-- ROLLBACK SQL BEGIN
-- ALTER TABLE m_workflows.runs DROP CONSTRAINT runs_retries_check;
-- ALTER TABLE m_workflows.runs DROP COLUMN retries;
-- ALTER TABLE m_workflows.runs DROP COLUMN refused;
-- ALTER TABLE m_workflows.runs DROP COLUMN job_id;
-- DELETE FROM core.schema_migrations
--  WHERE source = 'm_workflows' AND version = 6;
-- ROLLBACK SQL END
ALTER TABLE runs
    ADD COLUMN job_id uuid,
    ADD COLUMN retries integer NOT NULL DEFAULT 0 CHECK (retries >= 0),
    ADD COLUMN refused boolean NOT NULL DEFAULT false;
