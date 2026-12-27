-- core/thumbnails migration 1: one preview per file and content (change shared-thumbnails,
-- design D1). The owner is the file, so a preview tells nothing about other files with the
-- same bytes. Forward-only.

CREATE TABLE core.thumbnails (
  household_id uuid        NOT NULL,
  id           uuid        NOT NULL,                      -- UUIDv7, stube:core:thumbnail:<id>
  owner_module text        NOT NULL,
  owner_type   text        NOT NULL,
  owner_id     uuid        NOT NULL,
  source_hash  bytea       NOT NULL CHECK (length(source_hash) = 32),
  size         smallint    NOT NULL,
  state        text        NOT NULL CHECK (state IN ('pending','ready','failed')),
  thumb_hash   bytea       CHECK (length(thumb_hash) = 32),
  width        integer     CHECK (width > 0),
  height       integer     CHECK (height > 0),
  recipe       text,
  failure      text,
  retry_at     timestamptz,                               -- NULL on a failure of the picture
  job_id       uuid,
  requested_by uuid,                                      -- account; NULL for service principals
  asked_at     timestamptz NOT NULL DEFAULT now(),
  created_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id),
  UNIQUE (household_id, owner_module, owner_type, owner_id, source_hash, size),
  CHECK (state <> 'ready' OR (thumb_hash IS NOT NULL AND width IS NOT NULL AND height IS NOT NULL))
);
CREATE INDEX thumbnails_pending ON core.thumbnails (requested_by) WHERE state = 'pending';

SELECT core.enable_tenant_isolation('core.thumbnails');
SELECT core.enable_instance_scope('core.thumbnails', ARRAY['SELECT','UPDATE','DELETE']);
