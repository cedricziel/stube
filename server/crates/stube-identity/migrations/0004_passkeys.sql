-- core/identity migration 4: passkeys and the state of in-flight WebAuthn
-- ceremonies (design.md §3).

CREATE TABLE passkeys (
  id uuid PRIMARY KEY,
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  credential_id bytea NOT NULL UNIQUE,
  passkey jsonb NOT NULL,
  name text NOT NULL,
  sign_count bigint NOT NULL,
  possibly_cloned boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL,
  last_used_at timestamptz
);
CREATE INDEX passkeys_account ON passkeys (account_id);
SELECT core.enable_instance_scope('passkeys', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE webauthn_ceremonies (
  id uuid PRIMARY KEY,
  kind text NOT NULL CHECK (kind IN ('registration', 'authentication')),
  state jsonb NOT NULL,
  account_id uuid,
  expires_at timestamptz NOT NULL
);
-- Expired ceremonies are deleted on every start.
CREATE INDEX webauthn_ceremonies_expiry ON webauthn_ceremonies (expires_at);
SELECT core.enable_instance_scope('webauthn_ceremonies', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
