-- core/db migration 6: one instance-wide JSON document of settings per module
-- (files design D25). Modules read and write their own document through
-- `ctx.instance_settings()`; instance scope admits the rows, no household does.
CREATE TABLE module_instance_settings (
  module_id text PRIMARY KEY,
  value jsonb NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid NOT NULL
);
SELECT core.enable_instance_scope('module_instance_settings', ARRAY['SELECT', 'INSERT', 'UPDATE']);
