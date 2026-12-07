-- App passwords (identity design.md §4): opaque `stube_app_` values used as the HTTP
-- Basic password on protocol routes under `/dav/`. Only the SHA-256 hash is stored.

CREATE TABLE app_passwords (
  id uuid PRIMARY KEY,
  token_hash bytea NOT NULL UNIQUE,
  prefix text NOT NULL,
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  household_id uuid NOT NULL REFERENCES households ON DELETE CASCADE,
  name text NOT NULL,
  scopes text[] NOT NULL,
  last_used_at timestamptz,
  created_at timestamptz NOT NULL
);
CREATE INDEX app_passwords_account ON app_passwords (account_id);
SELECT core.enable_instance_scope('app_passwords', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
