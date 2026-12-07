-- core/db migration 4: household and per-account module settings. A row with
-- a NULL account_id holds household settings; schemas and defaults live in
-- the modules and the core compiles them at startup.
CREATE TABLE settings (
  household_id uuid NOT NULL,
  module_id text NOT NULL,
  account_id uuid,
  value jsonb NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid
);
CREATE UNIQUE INDEX settings_key ON settings (household_id, module_id, account_id) NULLS NOT DISTINCT;
SELECT core.enable_tenant_isolation('settings');
