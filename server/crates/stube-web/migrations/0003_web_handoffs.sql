-- core/web migration 3: the one-minute codes a webview of the General app
-- redeems for a web session (client-architecture design D28). Only the
-- SHA-256 of the code is stored; a consumed code is deleted. Instance scope
-- only: a household transaction sees no row, and the hourly sweeper deletes
-- expired codes.

CREATE TABLE core.web_handoffs (
  code_hash bytea PRIMARY KEY CHECK (octet_length(code_hash) = 32),
  account_id uuid NOT NULL REFERENCES core.accounts ON DELETE CASCADE,
  household_id uuid NOT NULL,
  parent_sid uuid NOT NULL,
  scopes text[] NOT NULL,
  expires_at timestamptz NOT NULL
);
SELECT core.enable_instance_scope('core.web_handoffs', ARRAY['SELECT', 'INSERT', 'DELETE']);
