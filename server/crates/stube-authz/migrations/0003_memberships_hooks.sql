-- core/authz migration 3: hooks on identity's core.memberships (design D3, D4, D16).
-- Memberships stay identity's single source of truth; these triggers keep the
-- caches and the ACL epoch honest and purge a removed member's tuples.

-- Any membership change moves the household's revision (check cache), membership
-- revision (listing cache) and ACL epoch (clients resync), each to a fresh sequence
-- value that a rollback never reuses.
CREATE FUNCTION authz_memberships_bump() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    INSERT INTO core.authz_revisions AS r (household_id, revision, membership_revision, acl_epoch)
      SELECT c.household_id, nextval('core.authz_revision_seq'),
             nextval('core.authz_revision_seq'), nextval('core.authz_revision_seq')
        FROM (SELECT household_id FROM changed UNION SELECT household_id FROM old_changed) c
       ORDER BY c.household_id
    ON CONFLICT (household_id) DO UPDATE SET
      revision = GREATEST(r.revision, EXCLUDED.revision),
      membership_revision = GREATEST(r.membership_revision, EXCLUDED.membership_revision),
      acl_epoch = GREATEST(r.acl_epoch, EXCLUDED.acl_epoch);
  ELSE
    INSERT INTO core.authz_revisions AS r (household_id, revision, membership_revision, acl_epoch)
      SELECT c.household_id, nextval('core.authz_revision_seq'),
             nextval('core.authz_revision_seq'), nextval('core.authz_revision_seq')
        FROM (SELECT DISTINCT household_id FROM changed) c
       ORDER BY c.household_id
    ON CONFLICT (household_id) DO UPDATE SET
      revision = GREATEST(r.revision, EXCLUDED.revision),
      membership_revision = GREATEST(r.membership_revision, EXCLUDED.membership_revision),
      acl_epoch = GREATEST(r.acl_epoch, EXCLUDED.acl_epoch);
  END IF;
  RETURN NULL;
END $$;

CREATE TRIGGER authz_memberships_rev_insert AFTER INSERT ON memberships
  REFERENCING NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_memberships_bump();
CREATE TRIGGER authz_memberships_rev_update AFTER UPDATE ON memberships
  REFERENCING OLD TABLE AS old_changed NEW TABLE AS changed
  FOR EACH STATEMENT EXECUTE FUNCTION authz_memberships_bump();
CREATE TRIGGER authz_memberships_rev_delete AFTER DELETE ON memberships
  REFERENCING OLD TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_memberships_bump();

-- A removed member loses every tuple naming their account in that household, so
-- rejoining restores no share; each purged tuple is audited as a system action.
-- The household's revision row is locked first, as every tuple write does (D6), so
-- the purge cannot deadlock with a concurrent write. Share links the member created
-- are revoked here once links exist (authorization group 11).
CREATE FUNCTION authz_memberships_purge() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO core.authz_revisions AS r (household_id, revision)
    VALUES (OLD.household_id, nextval('core.authz_revision_seq'))
  ON CONFLICT (household_id) DO UPDATE SET revision = r.revision;
  WITH purged AS (
    DELETE FROM core.authz_tuples
     WHERE household_id = OLD.household_id
       AND subject_type = 'core/account' AND subject_id = OLD.account_id
    RETURNING household_id, object_type, object_id, relation, subject_type, subject_id,
              subject_relation, expires_at)
  INSERT INTO core.authz_audit (id, household_id, actor_type, action, object_type, object_id,
                                relation, subject_type, subject_id, subject_relation, expires_at)
    SELECT gen_random_uuid(), household_id, 'system', 'tuple.removed', object_type, object_id,
           relation, subject_type, subject_id, subject_relation, expires_at
      FROM purged;
  RETURN NULL;
END $$;

CREATE TRIGGER authz_memberships_purge AFTER DELETE ON memberships
  FOR EACH ROW EXECUTE FUNCTION authz_memberships_purge();
