-- Instance-admin retries have their own replay namespace; they cannot read or
-- overwrite household replay records through an instance transaction.
CREATE TABLE core.instance_idempotency_keys (
  household_id uuid        NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000'
                            CHECK (household_id = '00000000-0000-0000-0000-000000000000'),
  principal_id uuid         NOT NULL,
  client_id    text         NOT NULL,
  key_hash     bytea        NOT NULL CHECK (octet_length(key_hash) = 32),
  fingerprint  bytea        NOT NULL CHECK (octet_length(fingerprint) = 32),
  state        text         NOT NULL CHECK (state IN ('in_flight', 'completed')),
  lock_token   uuid,
  locked_until timestamptz,
  sealed       boolean      NOT NULL DEFAULT false,
  status       smallint,
  headers      jsonb,
  body         bytea,
  created_at   timestamptz  NOT NULL DEFAULT now(),
  expires_at   timestamptz  NOT NULL DEFAULT now() + interval '24 hours',
  PRIMARY KEY (household_id, principal_id, client_id, key_hash),
  CHECK (state = 'completed' OR (lock_token IS NOT NULL AND locked_until IS NOT NULL)),
  CHECK (state = 'in_flight' OR status IS NOT NULL)
);
CREATE INDEX instance_idempotency_keys_expires_at
  ON core.instance_idempotency_keys (expires_at);
SELECT core.enable_instance_scope(
  'core.instance_idempotency_keys', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']
);
