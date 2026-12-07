-- core/db migration 5: requested exports of household or account data. The
-- archive lives in blob storage; this row holds its state and reference.
CREATE TABLE exports (
  household_id uuid NOT NULL,
  id uuid NOT NULL,
  account_id uuid NOT NULL,
  scope text NOT NULL CHECK (scope IN ('household', 'account')),
  status text NOT NULL CHECK (status IN ('pending', 'running', 'complete', 'failed')),
  blob_hash text,
  error jsonb,
  created_at timestamptz NOT NULL DEFAULT now(),
  completed_at timestamptz,
  expires_at timestamptz,
  PRIMARY KEY (household_id, id)
);
SELECT core.enable_tenant_isolation('exports');
SELECT core.enable_instance_scope('exports', ARRAY['SELECT', 'DELETE']);
