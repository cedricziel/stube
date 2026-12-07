-- core/authz migration 4: groups (design D4). The table lands with the share
-- endpoints, whose group subjects are validated against it; authorization's group
-- REST endpoints (task group 9) add their routes on top.

CREATE TABLE groups (
  id uuid PRIMARY KEY,
  household_id uuid NOT NULL REFERENCES households (id),
  name text NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
  created_by uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (household_id, name));
SELECT core.enable_tenant_isolation('groups');
SELECT core.enable_instance_scope('groups', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
