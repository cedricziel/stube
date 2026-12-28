-- Links that set up a device's calendar and contacts apps (one-tap-device-setup design.md).
-- Only the SHA-256 hash of a link's token is stored; the app password is made when the
-- link is used. An account has one open link per household.
-- Rollback: an older server refuses to start on a database with this migration;
-- restore the backup taken before the upgrade.

CREATE TABLE device_setups (
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  household_id uuid NOT NULL REFERENCES households ON DELETE CASCADE,
  -- The sign-in that made the link; its sign-out ends the link.
  session_id uuid NOT NULL,
  token_hash bytea NOT NULL UNIQUE,
  name text NOT NULL,
  apps text[] NOT NULL,
  replaces uuid[] NOT NULL,
  created_at timestamptz NOT NULL,
  expires_at timestamptz NOT NULL,
  used_at timestamptz,
  PRIMARY KEY (account_id, household_id)
);
CREATE INDEX device_setups_expiry ON device_setups (expires_at);
SELECT core.enable_instance_scope('device_setups', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

-- The passwords of the same device that this one ends when it is first used.
ALTER TABLE app_passwords ADD COLUMN replaces uuid[] NOT NULL DEFAULT '{}';
