-- core/identity migration 1: accounts, household settings, memberships,
-- join blocks, invitations and the recovery audit (design.md §3). Runs with
-- `core` first on the search_path; tables are named unqualified.

CREATE TABLE accounts (
  id uuid PRIMARY KEY,
  kind text NOT NULL CHECK (kind IN ('person', 'service')),
  username text NOT NULL UNIQUE CHECK (username = lower(username)),
  display_name text NOT NULL,
  email text,
  email_verified boolean NOT NULL DEFAULT false,
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled')),
  instance_admin boolean NOT NULL DEFAULT false,
  version bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL,
  last_login_at timestamptz
);
SELECT core.enable_instance_scope('accounts', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE household_settings (
  household_id uuid PRIMARY KEY REFERENCES households ON DELETE CASCADE,
  suspended_at timestamptz,
  version bigint NOT NULL DEFAULT 1
);
SELECT core.enable_instance_scope('household_settings', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE memberships (
  household_id uuid REFERENCES households ON DELETE CASCADE,
  account_id uuid REFERENCES accounts ON DELETE CASCADE,
  role text NOT NULL CHECK (role IN ('owner', 'admin', 'member', 'guest')),
  created_at timestamptz NOT NULL,
  PRIMARY KEY (household_id, account_id)
);
CREATE INDEX memberships_account ON memberships (account_id);
SELECT core.enable_instance_scope('memberships', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
SELECT core.enable_tenant_isolation('memberships');

CREATE TABLE join_blocks (
  household_id uuid REFERENCES households ON DELETE CASCADE,
  account_id uuid,
  reason text NOT NULL CHECK (reason IN ('removed', 'left', 'declined')),
  PRIMARY KEY (household_id, account_id)
);
SELECT core.enable_instance_scope('join_blocks', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
-- Written with the membership change it records, in the same household
-- transaction.
SELECT core.enable_tenant_isolation('join_blocks');

CREATE TABLE invitations (
  id uuid PRIMARY KEY,
  household_id uuid NOT NULL REFERENCES households ON DELETE CASCADE,
  token_hash bytea NOT NULL UNIQUE,
  role text NOT NULL CHECK (role IN ('owner', 'admin', 'member', 'guest')),
  max_uses int NOT NULL CHECK (max_uses > 0),
  uses int NOT NULL DEFAULT 0 CHECK (uses >= 0 AND uses <= max_uses),
  expires_at timestamptz NOT NULL,
  revoked_at timestamptz,
  created_by uuid NOT NULL
);
CREATE INDEX invitations_household ON invitations (household_id);
SELECT core.enable_instance_scope('invitations', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
SELECT core.enable_tenant_isolation('invitations');

CREATE TABLE recovery_audit (
  id uuid PRIMARY KEY,
  account_id uuid NOT NULL,
  issued_by uuid NOT NULL,
  issued_at timestamptz NOT NULL,
  used_at timestamptz
);
SELECT core.enable_instance_scope('recovery_audit', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
