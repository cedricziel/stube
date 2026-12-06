-- core/identity migration 2: password plus TOTP credentials, recovery codes
-- (keyed MAC tags, design.md §8) and one-time setup and recovery links.

CREATE TABLE password_credentials (
  account_id uuid PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,
  phc text NOT NULL,
  totp_secret_sealed bytea NOT NULL,
  totp_last_step bigint NOT NULL DEFAULT 0,
  updated_at timestamptz NOT NULL
);
SELECT core.enable_instance_scope('password_credentials', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE recovery_codes (
  account_id uuid REFERENCES accounts ON DELETE CASCADE,
  code_mac bytea NOT NULL,
  used_at timestamptz,
  PRIMARY KEY (account_id, code_mac)
);
SELECT core.enable_instance_scope('recovery_codes', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE one_time_links (
  id uuid PRIMARY KEY,
  kind text NOT NULL CHECK (kind IN ('setup', 'recovery')),
  token_hash bytea NOT NULL UNIQUE,
  account_id uuid,
  issued_by uuid,
  expires_at timestamptz,
  used_at timestamptz
);
SELECT core.enable_instance_scope('one_time_links', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
