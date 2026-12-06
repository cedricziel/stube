-- core/authz migration 1: relationship tuples, the tuples of removed objects,
-- and the per-household revisions that key the caches (design D4, D6, D11,
-- D16). Runs with `core` first on the search_path; function bodies qualify
-- every name, since they run with the caller's search_path.

CREATE TABLE authz_tuples (
  id uuid PRIMARY KEY,
  household_id uuid NOT NULL REFERENCES households (id),
  object_type text NOT NULL,
  object_id uuid NOT NULL,
  relation text NOT NULL,
  subject_type text NOT NULL,
  subject_id uuid NOT NULL,
  subject_relation text,
  expires_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid,
  CONSTRAINT authz_tuples_key UNIQUE NULLS NOT DISTINCT
    (household_id, object_type, object_id, relation, subject_type, subject_id, subject_relation)
);
CREATE INDEX authz_tuples_by_subject ON authz_tuples
  (household_id, subject_type, subject_id, relation, object_type)
  INCLUDE (object_id, subject_relation, expires_at);
CREATE INDEX authz_tuples_by_relation ON authz_tuples
  (household_id, relation, subject_type, object_type) INCLUDE (object_id, subject_id);
CREATE INDEX authz_tuples_by_expiry ON authz_tuples (household_id, expires_at)
  WHERE expires_at IS NOT NULL;
SELECT core.enable_tenant_isolation('authz_tuples');
SELECT core.enable_instance_scope('authz_tuples', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

-- Tuples of removed objects, kept 30 days for `check_removed` (D11).
CREATE TABLE authz_removed_tuples (
  LIKE authz_tuples INCLUDING DEFAULTS,
  removed_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id)
);
CREATE INDEX authz_removed_tuples_by_object ON authz_removed_tuples
  (household_id, object_type, object_id);
SELECT core.enable_tenant_isolation('authz_removed_tuples');
SELECT core.enable_instance_scope('authz_removed_tuples', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

-- Revisions come from one global sequence, so a rolled-back number is never
-- reused and a later commit always yields a new cache key (D6).
CREATE SEQUENCE authz_revision_seq;

CREATE TABLE authz_revisions (
  household_id uuid PRIMARY KEY REFERENCES households (id),
  revision bigint NOT NULL,
  membership_revision bigint NOT NULL DEFAULT 0,
  acl_epoch bigint NOT NULL DEFAULT 0,
  -- The latest tuple expiry already folded into acl_epoch (D16).
  expiry_watermark timestamptz NOT NULL DEFAULT '-infinity'
);
SELECT core.enable_tenant_isolation('authz_revisions');
SELECT core.enable_instance_scope('authz_revisions', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE authz_type_revisions (
  household_id uuid REFERENCES households (id),
  object_type text,
  revision bigint NOT NULL,
  PRIMARY KEY (household_id, object_type)
);
SELECT core.enable_tenant_isolation('authz_type_revisions');
SELECT core.enable_instance_scope('authz_type_revisions', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

-- Every statement that changes tuples moves the revision of each household it
-- touched; the upsert also locks that household's row until commit, so tuple
-- writes per household serialise (D6).
CREATE FUNCTION authz_bump_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO core.authz_revisions AS r (household_id, revision)
    SELECT c.household_id, nextval('core.authz_revision_seq')
      FROM (SELECT DISTINCT household_id FROM changed) c
  ON CONFLICT (household_id) DO UPDATE SET revision = EXCLUDED.revision;
  RETURN NULL;
END $$;

CREATE TRIGGER authz_tuples_rev_insert AFTER INSERT ON authz_tuples
  REFERENCING NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_bump_revision();
CREATE TRIGGER authz_tuples_rev_update AFTER UPDATE ON authz_tuples
  REFERENCING NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_bump_revision();
CREATE TRIGGER authz_tuples_rev_delete AFTER DELETE ON authz_tuples
  REFERENCING OLD TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION authz_bump_revision();
