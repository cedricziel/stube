-- Rollback: disable Workflows subscriptions and drain workers, then run the
-- rollback SQL in one transaction. The previous binary refuses to start while
-- version 5 is recorded. Restore the pre-upgrade backup first if the stored run
-- sources must be retained.
-- ROLLBACK SQL BEGIN
-- ALTER TABLE m_workflows.runs DROP CONSTRAINT runs_source_check;
-- ALTER TABLE m_workflows.runs DROP COLUMN list_id;
-- ALTER TABLE m_workflows.runs DROP COLUMN collection_id;
-- DELETE FROM core.schema_migrations
--  WHERE source = 'm_workflows' AND version = 5;
-- ROLLBACK SQL END
ALTER TABLE runs
    ADD COLUMN collection_id text,
    ADD COLUMN list_id text;
ALTER TABLE runs ADD CONSTRAINT runs_source_check CHECK (
    (collection_id IS NULL AND list_id IS NULL)
    OR (
        collection_id IS NOT NULL
        AND list_id IS NOT NULL
        AND collection_id LIKE 'stube:%' AND char_length(collection_id) <= 200
        AND list_id LIKE 'stube:%' AND char_length(list_id) <= 200
    )
);
