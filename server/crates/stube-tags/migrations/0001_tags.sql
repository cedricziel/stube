-- core/tags migration 1: the tags themselves (object-tags design D1).
-- To go back, restore the backup made before the upgrade with the previous image.

CREATE TABLE core.tags (
  household_id uuid NOT NULL,
  id           uuid NOT NULL,
  -- The account whose private tag it is. NULL: a tag of the household.
  owner_id     uuid,
  name         text NOT NULL,
  -- The name as it is compared: NFKC without case.
  name_key     text NOT NULL,
  colour       text CHECK (colour IN ('red', 'orange', 'green', 'teal', 'blue', 'purple', 'grey')),
  created_by   uuid NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id)
);
CREATE UNIQUE INDEX tags_private_name
  ON core.tags (household_id, owner_id, name_key) WHERE owner_id IS NOT NULL;
CREATE UNIQUE INDEX tags_household_name
  ON core.tags (household_id, name_key) WHERE owner_id IS NULL;
SELECT core.enable_tenant_isolation('core.tags');
-- The household purge deletes in instance scope.
SELECT core.enable_instance_scope('core.tags', ARRAY['SELECT', 'DELETE']);
