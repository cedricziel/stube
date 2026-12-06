-- core/gateway migration 1: stored responses per Idempotency-Key (api-gateway design §8).
-- Transient: rows expire after 24 hours and are swept; a household's rows are purged
-- when it is deleted. key_hash is the SHA-256 of the key value, which is never stored.
CREATE TABLE core.idempotency_keys (
  household_id uuid        NOT NULL,
  -- The account id, or the link uuid for Link principals.
  principal_id uuid        NOT NULL,
  client_id    text        NOT NULL,
  key_hash     bytea       NOT NULL CHECK (octet_length(key_hash) = 32),
  fingerprint  bytea       NOT NULL CHECK (octet_length(fingerprint) = 32),
  state        text        NOT NULL CHECK (state IN ('in_flight', 'completed')),
  lock_token   uuid,
  locked_until timestamptz,
  sealed       boolean     NOT NULL DEFAULT false,
  status       smallint,
  headers      jsonb,
  -- Plaintext, or AEAD ciphertext when sealed.
  body         bytea,
  created_at   timestamptz NOT NULL DEFAULT now(),
  expires_at   timestamptz NOT NULL DEFAULT now() + interval '24 hours',
  PRIMARY KEY (household_id, principal_id, client_id, key_hash),
  CHECK (state = 'completed' OR (lock_token IS NOT NULL AND locked_until IS NOT NULL)),
  CHECK (state = 'in_flight' OR status IS NOT NULL)
);
CREATE INDEX idempotency_keys_expires_at ON core.idempotency_keys (expires_at);
SELECT core.enable_tenant_isolation('core.idempotency_keys');
-- The expiry sweeper and the household purge read and delete across households.
SELECT core.enable_instance_scope('core.idempotency_keys', ARRAY['SELECT', 'DELETE']);
