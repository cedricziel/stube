-- core/db migration 17: when the deletion of a household's data started.
-- Rollback (R23): `ALTER TABLE core.households DROP COLUMN purge_started_at;`. The previous
-- binary neither reads nor writes it.
ALTER TABLE core.households ADD COLUMN purge_started_at timestamptz;
