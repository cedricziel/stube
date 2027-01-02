-- core/db migration 18: when the 30 days before deleting a deleted household's data started.
-- Rollback (R23): `ALTER TABLE core.households DROP COLUMN tracked_since;`. The previous
-- binary neither reads nor writes it.
ALTER TABLE core.households ADD COLUMN tracked_since timestamptz NOT NULL DEFAULT now();
