-- core/db migration 7: whether a module's request transaction may commit what it
-- wrote (core-foundation D14). `p_lock` is the name of the module's lock. Rollback (R23): restore the pre-upgrade backup and
-- the previous binary; the function holds no data.
--
-- 'ok': nothing written, or the household has not turned the module off and the
-- shared side of the module's lock is held until the transaction ends.
-- 'off': the household turned it off. 'busy': the lock was not free within the
-- caller's `lock_timeout`, which a migrated function may not set. 'isolation': the transaction would read a choice from before the lock.
CREATE FUNCTION module_write_gate(p_household uuid, p_module text, p_lock text)
RETURNS text LANGUAGE plpgsql AS $$
DECLARE
  lock_key bigint := hashtextextended(p_lock, 0);
BEGIN
  IF pg_current_xact_id_if_assigned() IS NULL THEN
    RETURN 'ok';
  END IF;
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RETURN 'isolation';
  END IF;
  -- Read before locking: a purge needs the choice off and must not be waited for.
  IF EXISTS (SELECT 1 FROM core.household_modules
             WHERE household_id = p_household AND module_id = p_module AND NOT enabled) THEN
    RETURN 'off';
  END IF;
  -- A try-lock also fails behind an exclusive request that only waits.
  IF NOT pg_try_advisory_xact_lock_shared(lock_key) THEN
    BEGIN
      PERFORM pg_advisory_xact_lock_shared(lock_key);
    EXCEPTION WHEN lock_not_available OR deadlock_detected THEN
      RETURN 'busy';
    END;
  END IF;
  -- A statement of its own, so it sees what committed while the lock was waited for.
  IF EXISTS (SELECT 1 FROM core.household_modules
             WHERE household_id = p_household AND module_id = p_module AND NOT enabled) THEN
    RETURN 'off';
  END IF;
  RETURN 'ok';
END $$;
