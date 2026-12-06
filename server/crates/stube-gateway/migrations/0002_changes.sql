-- core/gateway migration 2: the change log behind `/changes` (api-gateway design §11).
-- One counter row per collection hands out a sequence number per transaction; its row
-- lock, held until commit, makes sequence numbers visible in commit order. Sync
-- metadata only: entries are pruned after 30 days and a household's rows are purged
-- when it is deleted.
CREATE TABLE core.change_counters (
  household_id uuid   NOT NULL,
  -- `<module>/<type>:<uuid>` or `<module>/<name>`.
  collection   text   NOT NULL,
  seq          bigint NOT NULL DEFAULT 0,
  PRIMARY KEY (household_id, collection)
);
CREATE TABLE core.change_log (
  household_id uuid        NOT NULL,
  collection   text        NOT NULL,
  seq          bigint      NOT NULL,
  -- The global id of the object.
  object_id    text        NOT NULL,
  -- 1 created, 2 updated, 3 destroyed.
  kind         smallint    NOT NULL CHECK (kind IN (1, 2, 3)),
  -- When the sequence number was taken, so it rises with seq and pruning by age
  -- removes the oldest transactions first.
  committed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (household_id, collection, seq, object_id)
);
CREATE INDEX change_log_committed_at ON core.change_log (committed_at);
SELECT core.enable_tenant_isolation('core.change_counters');
SELECT core.enable_tenant_isolation('core.change_log');
-- The retention sweeper and the household purge read and delete across households.
SELECT core.enable_instance_scope('core.change_log', ARRAY['SELECT', 'DELETE']);
SELECT core.enable_instance_scope('core.change_counters', ARRAY['SELECT', 'DELETE']);
