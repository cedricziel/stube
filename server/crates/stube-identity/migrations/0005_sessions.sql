-- core/identity migration 5: browser sessions of the server-rendered pages
-- (design.md §3). Only the SHA-256 hash of the cookie value is stored.

CREATE TABLE sessions (
  id uuid PRIMARY KEY,
  token_hash bytea NOT NULL UNIQUE,
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  restricted boolean NOT NULL DEFAULT false,
  amr text[] NOT NULL,
  auth_time timestamptz NOT NULL,
  csrf_secret bytea NOT NULL,
  pending jsonb,
  created_at timestamptz NOT NULL,
  last_seen_at timestamptz NOT NULL,
  ip inet,
  user_agent text
);
CREATE INDEX sessions_account ON sessions (account_id);
SELECT core.enable_instance_scope('sessions', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
