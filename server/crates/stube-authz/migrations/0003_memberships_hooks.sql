-- core/authz migration 3: hooks on identity's core.memberships (design D3, D4, D16).
-- Memberships stay identity's single source of truth; these triggers keep the
-- caches and the ACL epoch honest and purge removed members' tuples.

-- Any membership change moves each touched household's revision (check cache),
-- membership revision (listing cache) and ACL epoch (clients resync). The revision
-- rows are locked in household order, as every multi-household statement does (D6),
-- and the new values are drawn only once the row lock is held, so a concurrent
-- writer can never leave them where they were. Households being deleted are
-- skipped: their revision rows go with them.
--
-- On delete, removed members also lose every tuple naming their account in that
-- household, live or retained for check_removed (D11), so rejoining restores no
-- share; each purged live tuple is audited as a system removal. Share links the
-- member created are revoked here once links exist (authorization group 11).
CREATE FUNCTION authz_memberships_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    INSERT INTO core.authz_revisions AS r (household_id, revision, membership_revision, acl_epoch)
      SELECT c.household_id, nextval('core.authz_revision_seq'),
             nextval('core.authz_revision_seq'), nextval('core.authz_revision_seq')
        FROM (SELECT household_id FROM changed UNION SELECT household_id FROM old_changed) c
       WHERE EXISTS (SELECT 1 FROM core.households h WHERE h.id = c.household_id)
       ORDER BY c.household_id
    ON CONFLICT (household_id) DO UPDATE SET
      revision = nextval('core.authz_revision_seq'),
      membership_revision = nextval('core.authz_revision_seq'),
      acl_epoch = nextval('core.authz_revision_seq');
  ELSE
    INSERT INTO core.authz_revisions AS r (household_id, revision, membership_revision, acl_epoch)
      SELECT c.household_id, nextval('core.authz_revision_seq'),
             nextval('core.authz_revision_seq'), nextval('core.authz_revision_seq')
        FROM (SELECT DISTINCT household_id FROM changed) c
       WHERE EXISTS (SELECT 1 FROM core.households h WHERE h.id = c.household_id)
       ORDER BY c.household_id
    ON CONFLICT (household_id) DO UPDATE SET
      revision = nextval('core.authz_revision_seq'),
      membership_revision = nextval('core.authz_revision_seq'),
      acl_epoch = nextval('core.authz_revision_seq');
  END IF;
  IF TG_OP = 'DELETE' THEN
    WITH purged AS (
      DELETE FROM core.authz_tuples t USING changed c
       WHERE t.household_id = c.household_id
         AND t.subject_type = 'core/account' AND t.subject_id = c.account_id
      RETURNING t.household_id, t.object_type, t.object_id, t.relation, t.subject_type,
                t.subject_id, t.subject_relation, t.expires_at)
    INSERT INTO core.authz_audit (id, household_id, actor_type, action, object_type, object_id,
                                  relation, subject_type, subject_id, subject_relation, expires_at)
      SELECT gen_random_uuid(), household_id, 'system', 'tuple.removed', object_type, object_id,
             relation, subject_type, subject_id, subject_relation, expires_at
        FROM purged;
    DELETE FROM core.authz_removed_tuples t USING changed c
     WHERE t.household_id = c.household_id
       AND t.subject_type = 'core/account' AND t.subject_id = c.account_id;
  END IF;
  RETURN NULL;
END $$;

CREATE TRIGGER authz_memberships_insert AFTER INSERT ON memberships
  REFERENCING NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_memberships_changed();
CREATE TRIGGER authz_memberships_update AFTER UPDATE ON memberships
  REFERENCING OLD TABLE AS old_changed NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_memberships_changed();
CREATE TRIGGER authz_memberships_delete AFTER DELETE ON memberships
  REFERENCING OLD TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_memberships_changed();
