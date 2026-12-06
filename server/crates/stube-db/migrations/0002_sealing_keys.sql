-- core/db migration 2: the key check of every master key version, recorded
-- at first use, so startup refuses a lost, foreign or truncated key file.
CREATE TABLE sealing_keys (
  version integer PRIMARY KEY CHECK (version > 0),
  key_check bytea NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);
SELECT core.enable_instance_scope('sealing_keys', ARRAY['SELECT', 'INSERT']);
