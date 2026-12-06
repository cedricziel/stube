-- core/web migration 1: the backend-for-frontend's browser sessions
-- (client-architecture design D16). Only the SHA-256 of the cookie value is
-- stored; refresh tokens are sealed. Instance scope only: a household
-- transaction sees no row.

CREATE TABLE web_sessions (
  id uuid PRIMARY KEY,
  token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  household_id uuid,
  refresh_sealed bytea,
  sid uuid,
  scopes text[] NOT NULL DEFAULT '{}',
  auth_time timestamptz,
  admin_refresh_sealed bytea,
  admin_sid uuid,
  admin_auth_time timestamptz,
  csrf_secret bytea NOT NULL CHECK (octet_length(csrf_secret) = 32),
  created_at timestamptz NOT NULL,
  last_seen_at timestamptz NOT NULL,
  idle_expires_at timestamptz NOT NULL,
  absolute_expires_at timestamptz NOT NULL,
  user_agent text,
  ip inet
);
CREATE INDEX web_sessions_expiry ON web_sessions (idle_expires_at);
SELECT core.enable_instance_scope('web_sessions', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
