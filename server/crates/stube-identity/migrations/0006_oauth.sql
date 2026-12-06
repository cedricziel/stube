-- core/identity migration 6: the OAuth 2.1 / OpenID Connect provider
-- (design.md §3): clients, consent grants, authorization codes, refresh
-- token families, revocations, device authorizations, signing keys and
-- personal access tokens. Consent grants are also visible to a household
-- transaction of their own household (the consent step writes them there).

CREATE TABLE oauth_clients (
  id text PRIMARY KEY,
  kind text NOT NULL CHECK (kind IN ('first_party', 'dynamic', 'cimd', 'service')),
  name text NOT NULL,
  redirect_uris text[] NOT NULL,
  grant_types text[] NOT NULL,
  auth_method text NOT NULL CHECK (auth_method IN ('none', 'client_secret_basic')),
  id_token_alg text NOT NULL DEFAULT 'RS256' CHECK (id_token_alg IN ('RS256', 'EdDSA')),
  secret_hash bytea,
  service_account_id uuid REFERENCES accounts ON DELETE CASCADE,
  allowed_scopes text[],
  metadata jsonb NOT NULL DEFAULT '{}',
  metadata_expires_at timestamptz,
  created_at timestamptz NOT NULL,
  last_used_at timestamptz
);
SELECT core.enable_instance_scope('oauth_clients', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE consent_grants (
  account_id uuid REFERENCES accounts ON DELETE CASCADE,
  client_id text REFERENCES oauth_clients ON DELETE CASCADE,
  household_id uuid NOT NULL REFERENCES households ON DELETE CASCADE,
  scopes text[] NOT NULL,
  updated_at timestamptz NOT NULL,
  PRIMARY KEY (account_id, client_id, household_id)
);
SELECT core.enable_instance_scope('consent_grants', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
SELECT core.enable_tenant_isolation('consent_grants');

CREATE TABLE authorization_codes (
  code_hash bytea PRIMARY KEY,
  client_id text NOT NULL REFERENCES oauth_clients ON DELETE CASCADE,
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  household_id uuid,
  redirect_uri text NOT NULL,
  code_challenge text NOT NULL,
  resource text NOT NULL,
  scopes text[] NOT NULL,
  nonce text,
  session_id uuid NOT NULL,
  auth_time timestamptz NOT NULL,
  expires_at timestamptz NOT NULL,
  used_at timestamptz,
  family_id uuid
);
SELECT core.enable_instance_scope('authorization_codes', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

-- The family ID is the `sid` of the tokens it issues. Deleting the account
-- or the client takes its grants along.
CREATE TABLE refresh_families (
  id uuid PRIMARY KEY,
  client_id text NOT NULL REFERENCES oauth_clients ON DELETE CASCADE,
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  household_id uuid,
  resource text NOT NULL,
  scopes text[] NOT NULL,
  auth_time timestamptz NOT NULL,
  created_at timestamptz NOT NULL,
  absolute_expires_at timestamptz NOT NULL,
  revoked_at timestamptz
);
CREATE INDEX refresh_families_account ON refresh_families (account_id);
CREATE INDEX refresh_families_household ON refresh_families (household_id);
SELECT core.enable_instance_scope('refresh_families', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE refresh_tokens (
  token_hash bytea PRIMARY KEY,
  family_id uuid NOT NULL REFERENCES refresh_families ON DELETE CASCADE,
  issued_at timestamptz NOT NULL,
  idle_expires_at timestamptz NOT NULL,
  rotated_at timestamptz
);
CREATE INDEX refresh_tokens_family ON refresh_tokens (family_id);
SELECT core.enable_instance_scope('refresh_tokens', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE revoked_sids (
  sid uuid PRIMARY KEY,
  revoked_at timestamptz NOT NULL,
  expires_at timestamptz NOT NULL
);
SELECT core.enable_instance_scope('revoked_sids', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE revoked_jti (
  jti uuid PRIMARY KEY,
  expires_at timestamptz NOT NULL
);
SELECT core.enable_instance_scope('revoked_jti', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE device_authorizations (
  device_code_hash bytea PRIMARY KEY,
  user_code text NOT NULL UNIQUE,
  client_id text NOT NULL REFERENCES oauth_clients ON DELETE CASCADE,
  scopes text[] NOT NULL,
  resource text NOT NULL,
  interval_s int NOT NULL,
  last_poll_at timestamptz,
  expires_at timestamptz NOT NULL,
  status text NOT NULL CHECK (status IN ('pending', 'approved', 'denied', 'consumed')),
  account_id uuid REFERENCES accounts ON DELETE CASCADE,
  household_id uuid,
  auth_time timestamptz
);
SELECT core.enable_instance_scope('device_authorizations', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE signing_keys (
  kid text PRIMARY KEY,
  alg text NOT NULL CHECK (alg IN ('EdDSA', 'RS256')),
  private_key_sealed bytea NOT NULL,
  public_jwk jsonb NOT NULL,
  publish_at timestamptz NOT NULL,
  activate_at timestamptz NOT NULL,
  retire_at timestamptz,
  unpublish_at timestamptz
);
SELECT core.enable_instance_scope('signing_keys', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE personal_access_tokens (
  id uuid PRIMARY KEY,
  token_hash bytea NOT NULL UNIQUE,
  prefix text NOT NULL,
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  household_id uuid NOT NULL REFERENCES households ON DELETE CASCADE,
  name text NOT NULL,
  resource text NOT NULL,
  scopes text[] NOT NULL,
  expires_at timestamptz NOT NULL,
  last_used_at timestamptz,
  created_at timestamptz NOT NULL
);
CREATE INDEX personal_access_tokens_account ON personal_access_tokens (account_id);
SELECT core.enable_instance_scope('personal_access_tokens', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
