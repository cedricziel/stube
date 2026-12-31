-- core/jobs migration 7: host-reserved automation parent on jobs and events
-- (household-workflows G8). Nullable and unchanged on existing rows; public
-- envelopes never include it and modules supply none.
--
-- Rollback, after stopping this binary and every worker (do not roll back as a
-- rolling mix: the previous binary's shared `INSERT` uses
-- `ON CONFLICT (household_id, kind, dedup_key)`, which no longer matches the
-- four-column `jobs_dedup` index and cannot be inferred, so every enqueue from an
-- old binary fails, including requests without a dedup key):
--   1. Wait for running marked jobs to stop, then cancel scheduled/pending marked
--      rows so the old three-column unique index can be rebuilt without duplicates:
--        UPDATE core.jobs SET state = 'cancelled', error_code = 'cancelled',
--               finished_at = now(), updated_at = now()
--         WHERE state IN ('scheduled', 'pending') AND automation_parent IS NOT NULL;
--   2. Restore the old schema and migration record:
--        DROP INDEX core.jobs_dedup;
--        ALTER TABLE core.jobs DROP COLUMN automation_parent;
--        ALTER TABLE core.events DROP COLUMN automation_parent;
--        CREATE UNIQUE INDEX jobs_dedup ON core.jobs (household_id, kind, dedup_key)
--          NULLS NOT DISTINCT
--          WHERE dedup_key IS NOT NULL AND state IN ('scheduled', 'pending');
--        DELETE FROM core.schema_migrations
--         WHERE source = 'core/jobs' AND version = 7;
--      Dropping the columns discards stored lineage; restore the pre-upgrade
--      backup instead if it must be retained.

ALTER TABLE core.jobs
  ADD COLUMN automation_parent uuid;
ALTER TABLE core.events
  ADD COLUMN automation_parent uuid;

DROP INDEX core.jobs_dedup;
CREATE UNIQUE INDEX jobs_dedup
  ON core.jobs (household_id, kind, dedup_key, automation_parent)
  NULLS NOT DISTINCT
  WHERE dedup_key IS NOT NULL AND state IN ('scheduled', 'pending');
