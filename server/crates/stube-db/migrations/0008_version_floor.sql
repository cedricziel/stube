-- core/db migration 8: the floor of the version numbers clients send back as a
-- precondition. A restore rewinds them, and a client may hold a number the old server
-- gave since the backup, so every next number starts above the time of the restore.
-- Rollback (R23): restore the pre-upgrade backup and the previous binary; the sequence
-- holds nothing that the record of restores does not.
--
-- A sequence, so that every household transaction can read it. The server raises it at
-- start and never lowers it.
CREATE SEQUENCE version_floor;

CREATE FUNCTION next_version(n bigint)
RETURNS bigint LANGUAGE sql AS $$
  SELECT GREATEST(n + 1, (SELECT last_value FROM core.version_floor))
$$;
