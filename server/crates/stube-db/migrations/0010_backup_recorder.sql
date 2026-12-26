-- core/db migration 10: how `stube backup` records an attempt. Its login reads
-- everything and writes nothing, so this function writes the one row for it.
--
-- The schema-only check refuses SECURITY DEFINER, a SET clause, set_config and DO. This
-- file is exempt by source, version and exact text (see `CORE_DB_0010`), so keep it to
-- what needs that: the function, its REVOKE and its grant.
-- Rollback (R23): restore the pre-upgrade backup and the previous binary.
CREATE FUNCTION core.record_backup_outcome(outcome text)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  -- The caller gets its own binding back.
  scope text := pg_catalog.current_setting('stube.scope', true);
  household text := pg_catalog.current_setting('stube.household_id', true);
BEGIN
  -- The table admits instance scope only, and row security binds its owner too.
  PERFORM pg_catalog.set_config('stube.scope', 'instance', true);
  PERFORM pg_catalog.set_config('stube.household_id', '', true);
  INSERT INTO core.backup_status AS s (last_attempt_at, last_success_at, last_outcome)
  VALUES (pg_catalog.now(), CASE WHEN outcome = 'ok' THEN pg_catalog.now() END, outcome)
  ON CONFLICT (only_row) DO UPDATE SET
    last_attempt_at = EXCLUDED.last_attempt_at,
    last_success_at = coalesce(EXCLUDED.last_success_at, s.last_success_at),
    last_outcome = EXCLUDED.last_outcome;
  PERFORM pg_catalog.set_config('stube.scope', coalesce(scope, ''), true);
  PERFORM pg_catalog.set_config('stube.household_id', coalesce(household, ''), true);
END $$;
REVOKE ALL ON FUNCTION core.record_backup_outcome(text) FROM PUBLIC;

-- Deployment provisioning creates the backup login and grants this too, for an install
-- where the login does not exist yet.
DO $$ BEGIN
  IF EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'stube_backup') THEN
    GRANT EXECUTE ON FUNCTION core.record_backup_outcome(text) TO stube_backup;
  END IF;
END $$;
