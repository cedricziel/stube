-- core/db migration 3: each household's choice of modules. Absent rows mean
-- the module's default; the instance configuration overrides both.
CREATE TABLE household_modules (
  household_id uuid NOT NULL,
  module_id text NOT NULL,
  enabled boolean NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid,
  PRIMARY KEY (household_id, module_id)
);
SELECT core.enable_tenant_isolation('household_modules');
-- Jobs and events check enablement across households.
SELECT core.enable_instance_scope('household_modules', ARRAY['SELECT']);
