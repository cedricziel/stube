-- core/identity migration 14: upstream identities linked to accounts (design.md §3,
-- `federation` spec "Linking by issuer and subject"). A link is found only by the pair
-- (`iss`, `sub`); `email` is what the provider reported when it was linked, for display.
-- A provider with links cannot be deleted, so removing one never takes away the way
-- somebody signs in; disabling it does not touch the links. Two providers never share an
-- issuer, as a link made through one would also sign in through the other.
-- Rollback: forward-only. Restore the pre-upgrade backup and start the previous binary.
ALTER TABLE identity_providers ADD UNIQUE (issuer);
CREATE TABLE federated_identities (
  id uuid PRIMARY KEY,
  account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  provider_id uuid NOT NULL REFERENCES identity_providers,
  iss text NOT NULL,
  sub text NOT NULL,
  email text,
  linked_at timestamptz NOT NULL,
  UNIQUE (iss, sub)
);
CREATE INDEX federated_identities_account ON federated_identities (account_id);
CREATE INDEX federated_identities_provider ON federated_identities (provider_id);
SELECT core.enable_instance_scope('federated_identities', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
