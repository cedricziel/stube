-- core/tags migration 2: what has a tag (object-tags design D1 and D7).
-- To go back, restore the backup made before the upgrade with the previous image.

CREATE TABLE core.tag_items (
  household_id uuid NOT NULL,
  tag_id       uuid NOT NULL,
  -- The global ID of an object of any module.
  subject      text NOT NULL,
  added_by     uuid NOT NULL,
  added_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, tag_id, subject),
  FOREIGN KEY (household_id, tag_id) REFERENCES core.tags (household_id, id) ON DELETE CASCADE
);
CREATE INDEX tag_items_subject ON core.tag_items (household_id, subject);
SELECT core.enable_tenant_isolation('core.tag_items');
-- The household purge deletes in instance scope.
SELECT core.enable_instance_scope('core.tag_items', ARRAY['SELECT', 'DELETE']);
