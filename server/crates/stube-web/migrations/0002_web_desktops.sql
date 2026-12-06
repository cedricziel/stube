-- core/web migration 2: each person's saved desktop per household
-- (client-architecture design D8). Tenant-isolated; the household purge
-- deletes rows in an instance transaction.

CREATE TABLE core.web_desktops (
  household_id uuid NOT NULL,
  account_id uuid NOT NULL,
  state jsonb NOT NULL CHECK (octet_length(state::text) <= 65536),
  version bigint NOT NULL DEFAULT 1,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, account_id)
);
SELECT core.enable_tenant_isolation('core.web_desktops');
SELECT core.enable_instance_scope('core.web_desktops', ARRAY['SELECT', 'DELETE']);
