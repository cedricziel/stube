-- core/authz migration 8: tie generation approvals to the creator's current
-- membership and, for shared collections, their exact direct grant tuple
-- (household-workflows D8). Runs after identity's memberships and authz tuples.
-- Rollback (uninstall): stop the server and every worker, disable comparison
-- approvals, then run this block before core/db 0015's block in one transaction.
-- It deletes only the core/authz 8 migration record. Restore the pre-upgrade
-- backup and start the previous binary instead if approvals must be retained.
-- ROLLBACK SQL BEGIN
-- DROP TRIGGER record_approvals_expiry ON core.authz_tuples;
-- DROP FUNCTION core.record_approvals_expiry();
-- DROP TRIGGER record_approvals_grant ON core.record_approvals;
-- DROP FUNCTION core.record_approvals_grant();
-- ALTER TABLE core.record_approvals
--   DROP CONSTRAINT record_approvals_tuple_fkey,
--   DROP CONSTRAINT record_approvals_creator_fkey;
-- ALTER TABLE core.authz_tuples DROP CONSTRAINT authz_tuples_household_id_key;
-- DELETE FROM core.schema_migrations
--  WHERE source = 'core/authz' AND version = 8;
-- ROLLBACK SQL END
ALTER TABLE core.authz_tuples
  ADD CONSTRAINT authz_tuples_household_id_key UNIQUE (household_id, id);
ALTER TABLE core.record_approvals
  ADD CONSTRAINT record_approvals_creator_fkey
    FOREIGN KEY (household_id, creator_id)
    REFERENCES core.memberships (household_id, account_id) ON DELETE CASCADE,
  ADD CONSTRAINT record_approvals_tuple_fkey
    FOREIGN KEY (household_id, tuple_id)
    REFERENCES core.authz_tuples (household_id, id) ON DELETE CASCADE;

CREATE FUNCTION core.record_approvals_grant() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  owner uuid;
BEGIN
  SELECT c.owner_id INTO owner
    FROM core.record_collections c
   WHERE c.household_id = NEW.household_id AND c.module = NEW.module
     AND c.id = NEW.collection_id;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'record approval names a missing collection';
  END IF;
  IF owner = NEW.creator_id THEN
    IF NEW.tuple_id IS NOT NULL THEN
      RAISE EXCEPTION 'owner approval cannot name a grant tuple';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.tuple_id IS NULL OR NOT EXISTS (
    SELECT 1 FROM core.authz_tuples t
     WHERE t.id = NEW.tuple_id AND t.household_id = NEW.household_id
       AND t.object_type = NEW.module || '/collection' AND t.object_id = NEW.collection_id
       AND t.relation IN ('reader', 'editor')
       AND t.subject_type = 'core/account' AND t.subject_id = NEW.creator_id
       AND t.subject_relation IS NULL
       AND (t.expires_at IS NULL OR t.expires_at > clock_timestamp())
  ) THEN
    RAISE EXCEPTION 'shared approval requires an exact direct reader or editor grant';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER record_approvals_grant BEFORE INSERT OR UPDATE ON core.record_approvals
  FOR EACH ROW EXECUTE FUNCTION core.record_approvals_grant();

-- Renewing or shortening a direct grant after it lapsed ends its approvals.
CREATE FUNCTION core.record_approvals_expiry() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.expires_at <= clock_timestamp() OR NEW.expires_at <= clock_timestamp() THEN
    DELETE FROM core.record_approvals
     WHERE household_id = NEW.household_id AND tuple_id = NEW.id;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER record_approvals_expiry AFTER UPDATE OF expires_at ON core.authz_tuples
  FOR EACH ROW EXECUTE FUNCTION core.record_approvals_expiry();
