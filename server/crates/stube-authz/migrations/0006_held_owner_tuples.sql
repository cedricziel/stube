-- core/authz migration 6: what a member owns is kept aside while they are away
-- (issue #1447). The membership triggers of 0003 purge every tuple naming a removed
-- account; its `owner` tuples move here and come back when the account joins the
-- household again. Nothing reads this table in a check. Rollback: the previous
-- version's function, which purges without keeping; the table is then unused.

CREATE TABLE authz_held_tuples (
  LIKE authz_tuples INCLUDING DEFAULTS,
  PRIMARY KEY (id),
  FOREIGN KEY (household_id) REFERENCES households (id) ON DELETE CASCADE,
  FOREIGN KEY (subject_id) REFERENCES accounts (id) ON DELETE CASCADE
);
CREATE INDEX authz_held_tuples_by_subject ON authz_held_tuples (household_id, subject_id);
CREATE INDEX authz_held_tuples_by_object ON authz_held_tuples
  (household_id, object_type, object_id);
SELECT core.enable_tenant_isolation('authz_held_tuples');
SELECT core.enable_instance_scope('authz_held_tuples', ARRAY['SELECT', 'INSERT', 'DELETE']);
CREATE TRIGGER authz_held_tuples_truncate BEFORE TRUNCATE ON authz_held_tuples
  FOR EACH STATEMENT EXECUTE FUNCTION authz_truncate_guard();

-- As in 0003, and: the delete keeps `owner` tuples aside, the insert brings them back.
CREATE OR REPLACE FUNCTION authz_memberships_changed() RETURNS trigger LANGUAGE plpgsql AS $$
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
      RETURNING t.*),
    -- What they own is kept aside, unless the account or household is going too.
    held AS (
      INSERT INTO core.authz_held_tuples
        SELECT p.* FROM purged p
         WHERE p.relation = 'owner' AND p.subject_relation IS NULL
           AND EXISTS (SELECT 1 FROM core.accounts a WHERE a.id = p.subject_id)
           AND EXISTS (SELECT 1 FROM core.households h WHERE h.id = p.household_id))
    INSERT INTO core.authz_audit (id, household_id, actor_type, action, object_type, object_id,
                                  relation, subject_type, subject_id, subject_relation, expires_at)
      SELECT gen_random_uuid(), household_id, 'system', 'tuple.removed', object_type, object_id,
             relation, subject_type, subject_id, subject_relation, expires_at
        FROM purged;
    DELETE FROM core.authz_removed_tuples t USING changed c
     WHERE t.household_id = c.household_id
       AND t.subject_type = 'core/account' AND t.subject_id = c.account_id;
  ELSIF TG_OP = 'INSERT' THEN
    WITH back AS (
      DELETE FROM core.authz_held_tuples t USING changed c
       WHERE t.household_id = c.household_id AND t.subject_id = c.account_id
      RETURNING t.*),
    restored AS (
      INSERT INTO core.authz_tuples SELECT * FROM back
      ON CONFLICT ON CONSTRAINT authz_tuples_key DO NOTHING
      RETURNING *)
    INSERT INTO core.authz_audit (id, household_id, actor_type, action, object_type, object_id,
                                  relation, subject_type, subject_id, subject_relation, expires_at)
      SELECT gen_random_uuid(), household_id, 'system', 'tuple.added', object_type, object_id,
             relation, subject_type, subject_id, subject_relation, expires_at
        FROM restored;
  END IF;
  RETURN NULL;
END $$;
