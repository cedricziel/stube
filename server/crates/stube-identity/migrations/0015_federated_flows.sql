-- core/identity migration 15: upstream sign-ins between leaving for the provider and
-- coming back (design.md §10). A row is found by the hash of `state` and of the cookie
-- of the browser that started it, works once, and is swept after ten minutes.
-- `session_id` is set when a signed-in person links an identity instead of signing in;
-- `fresh` when the provider was asked to authenticate the person again.
-- Rollback: forward-only. Restore the pre-upgrade backup and start the previous binary.
CREATE TABLE federated_flows (
  state_hash bytea PRIMARY KEY,
  browser_hash bytea NOT NULL,
  provider_id uuid NOT NULL REFERENCES identity_providers ON DELETE CASCADE,
  session_id uuid REFERENCES sessions ON DELETE CASCADE,
  nonce text NOT NULL,
  code_verifier text NOT NULL,
  next text NOT NULL,
  fresh boolean NOT NULL,
  created_at timestamptz NOT NULL
);
CREATE INDEX federated_flows_created ON federated_flows (created_at);
SELECT core.enable_instance_scope('federated_flows', ARRAY['SELECT', 'INSERT', 'DELETE']);
