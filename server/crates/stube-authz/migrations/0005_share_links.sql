-- core/authz migration 5: share links (design D4, D13). Only the token's SHA-256 is
-- stored; the secret is shown once, at creation. Links are tenant-isolated and
-- instance-scoped: redeem looks a token's hash up before the household is known.

CREATE TABLE share_links (
  id uuid PRIMARY KEY,
  household_id uuid NOT NULL REFERENCES households (id),
  object_type text NOT NULL,
  object_id uuid NOT NULL,
  relation text NOT NULL,
  token_hash bytea NOT NULL UNIQUE,
  password_hash text,
  expires_at timestamptz NOT NULL,
  revoked_at timestamptz,
  failed_attempts int NOT NULL DEFAULT 0,
  window_started_at timestamptz,
  created_by uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX share_links_by_object ON share_links (household_id, object_type, object_id);
CREATE INDEX share_links_by_creator ON share_links (household_id, created_by);
SELECT core.enable_tenant_isolation('share_links');
SELECT core.enable_instance_scope('share_links', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

-- Removing a member revokes every link that member created, in the same statement
-- as the purge of their tuples (D13, D17), so a link cannot outlive its creator.
CREATE FUNCTION authz_revoke_member_links() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  UPDATE core.share_links l
     SET revoked_at = now()
    FROM removed r
   WHERE l.household_id = r.household_id
     AND l.created_by = r.account_id
     AND l.revoked_at IS NULL;
  RETURN NULL;
END $$;

CREATE TRIGGER authz_memberships_revoke_links AFTER DELETE ON memberships
  REFERENCING OLD TABLE AS removed FOR EACH STATEMENT
  EXECUTE FUNCTION authz_revoke_member_links();
