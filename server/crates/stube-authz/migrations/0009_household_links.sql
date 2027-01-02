-- core/authz migration 9: deleting a household, or bringing it back, revokes its
-- share links (household-deletion D4). Both edges run the same statement, so a
-- link left from before this migration is revoked by the undo too.
-- Rollback (uninstall): stop the server, then drop the trigger and function and
-- delete this migration's row:
--   DROP TRIGGER authz_households_revoke_links ON core.households;
--   DROP FUNCTION core.authz_revoke_household_links();
--   DELETE FROM core.schema_migrations
--    WHERE source = 'core/authz' AND version = 9;

CREATE FUNCTION core.authz_revoke_household_links() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  UPDATE core.share_links
     SET revoked_at = now()
   WHERE household_id = NEW.id AND revoked_at IS NULL;
  RETURN NULL;
END $$;

CREATE TRIGGER authz_households_revoke_links AFTER UPDATE OF deleted_at ON core.households
  FOR EACH ROW
  WHEN (OLD.deleted_at IS DISTINCT FROM NEW.deleted_at)
  EXECUTE FUNCTION core.authz_revoke_household_links();
