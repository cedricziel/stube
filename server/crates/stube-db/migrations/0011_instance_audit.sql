-- core/db migration 11: what server admins changed for the whole server
-- (manage-mounts design D6). Household owners and admins cannot read it, so its details
-- may name a folder of the server.
-- Rollback (R23): `DROP TABLE core.instance_audit; DROP FUNCTION
-- core.instance_audit_guard();`. The previous binary neither reads nor writes it.
CREATE TABLE instance_audit (
  id uuid PRIMARY KEY,
  occurred_at timestamptz NOT NULL DEFAULT now(),
  -- No foreign key: an entry outlives its account.
  account_id uuid NOT NULL,
  -- A module id.
  module_id text NOT NULL,
  action text NOT NULL,
  object_id text NOT NULL,
  details jsonb NOT NULL
);
CREATE INDEX instance_audit_by_time ON instance_audit (occurred_at);
SELECT core.enable_instance_scope('instance_audit', ARRAY['SELECT', 'INSERT', 'DELETE']);

-- Append only: nothing changes an entry, and the clean-up deletes it after a year.
CREATE FUNCTION instance_audit_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' AND OLD.occurred_at < now() - interval '365 days' THEN
    RETURN OLD;
  END IF;
  RAISE EXCEPTION 'instance audit entries are kept as written for 365 days';
END $$;

CREATE TRIGGER instance_audit_guard BEFORE UPDATE OR DELETE ON instance_audit
  FOR EACH ROW EXECUTE FUNCTION instance_audit_guard();
CREATE TRIGGER instance_audit_guard_truncate BEFORE TRUNCATE ON instance_audit
  FOR EACH STATEMENT EXECUTE FUNCTION instance_audit_guard();
