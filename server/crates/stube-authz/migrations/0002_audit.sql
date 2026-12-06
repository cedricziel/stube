-- core/authz migration 2: the append-only permission audit log (design D4).
-- Append-only is enforced by a guard trigger, not a policy (R22).

CREATE TABLE authz_audit (
  id uuid PRIMARY KEY,
  household_id uuid NOT NULL,
  occurred_at timestamptz NOT NULL DEFAULT now(),
  actor_type text NOT NULL CHECK (actor_type IN ('account', 'link', 'system')),
  actor_id uuid,
  client_id text,
  request_id text,
  action text NOT NULL CHECK (action IN ('tuple.added', 'tuple.updated', 'tuple.removed',
    'link.created', 'link.revoked', 'link.redeemed', 'link.redeem_failed')),
  object_type text NOT NULL,
  object_id uuid NOT NULL,
  relation text,
  subject_type text,
  subject_id uuid,
  subject_relation text,
  expires_at timestamptz
);
CREATE INDEX authz_audit_by_object ON authz_audit
  (household_id, object_type, object_id, occurred_at DESC);
CREATE INDEX authz_audit_by_time ON authz_audit (household_id, occurred_at DESC);
SELECT core.enable_tenant_isolation('authz_audit');
-- Instance scope: the prune job, the household purge and the membership purge
-- trigger (which audits as `system`).
SELECT core.enable_instance_scope('authz_audit', ARRAY['SELECT', 'INSERT', 'DELETE']);

-- Entries are never updated; only instance scope (prune, purge) deletes them;
-- instance scope appends only `system` entries.
CREATE FUNCTION authz_audit_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    RAISE EXCEPTION 'authz audit entries cannot be updated';
  END IF;
  IF TG_OP IN ('DELETE', 'TRUNCATE') THEN
    IF NOT core.in_instance_scope() THEN
      RAISE EXCEPTION 'authz audit entries can be deleted only in instance scope';
    END IF;
    RETURN OLD;
  END IF;
  IF core.in_instance_scope() AND NEW.actor_type <> 'system' THEN
    RAISE EXCEPTION 'instance scope appends only system audit entries';
  END IF;
  RETURN NEW;
END $$;

CREATE TRIGGER authz_audit_guard BEFORE INSERT OR UPDATE OR DELETE ON authz_audit
  FOR EACH ROW EXECUTE FUNCTION authz_audit_guard();
CREATE TRIGGER authz_audit_guard_truncate BEFORE TRUNCATE ON authz_audit
  FOR EACH STATEMENT EXECUTE FUNCTION authz_audit_guard();
