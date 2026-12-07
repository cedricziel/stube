-- core/jobs migration 3: the event outbox, its per-household heads, and the subscriber
-- scan watermarks and per-household delivery lanes (jobs-and-events D1, D7). The event
-- tables have no FK to core.households: events outlive the household row (D9).

CREATE SEQUENCE core.event_position;

CREATE TABLE core.events (
  id                 uuid PRIMARY KEY,
  household_id       uuid NOT NULL,
  txid               xid8 NOT NULL DEFAULT pg_current_xact_id(),
  seq                bigint GENERATED ALWAYS AS IDENTITY,
  -- NULL until sequenced; instance-wide, never sent to clients.
  position           bigint UNIQUE,
  -- NULL until sequenced; dense per household, the SSE id (D8).
  household_position bigint,
  type               text NOT NULL,
  module             text NOT NULL,
  subject            text NOT NULL,
  collection         text,
  coll_state         text,
  envelope           jsonb NOT NULL,
  created_at         timestamptz NOT NULL DEFAULT now()
) WITH (fillfactor = 80);
CREATE INDEX events_unsequenced ON core.events (txid, seq) WHERE position IS NULL;
CREATE INDEX events_household ON core.events (household_id, position);
CREATE UNIQUE INDEX events_household_position ON core.events (household_id, household_position);

-- Written only by the sequencer: the highest household_position assigned.
CREATE TABLE core.event_household_heads (
  household_id uuid PRIMARY KEY,
  head         bigint NOT NULL
);

-- One row per subscriber: the highest position routed into its lanes.
CREATE TABLE core.event_subscriptions (
  subscriber   text PRIMARY KEY,
  scanned      bigint NOT NULL,
  last_seen_at timestamptz NOT NULL
);

-- One cursor per (subscriber, household).
CREATE TABLE core.event_lanes (
  subscriber       text NOT NULL REFERENCES core.event_subscriptions ON DELETE CASCADE,
  household_id     uuid NOT NULL,
  position         bigint NOT NULL,
  target           bigint NOT NULL,
  attempt          integer NOT NULL DEFAULT 0,
  first_failed_at  timestamptz,
  next_attempt_at  timestamptz NOT NULL DEFAULT now(),
  error_code       text CHECK (error_code ~ '^[a-z][a-z0-9-]{0,63}$'),
  claim_token      uuid,
  lease_expires_at timestamptz,
  PRIMARY KEY (subscriber, household_id)
) WITH (fillfactor = 70);
CREATE INDEX lanes_due ON core.event_lanes (next_attempt_at) WHERE position < target;

SELECT core.enable_tenant_isolation('core.events');
SELECT core.enable_instance_scope('core.events', ARRAY['SELECT', 'UPDATE', 'DELETE']);
SELECT core.enable_tenant_isolation('core.event_lanes');
SELECT core.enable_instance_scope('core.event_lanes', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
SELECT core.enable_instance_scope('core.event_subscriptions', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
SELECT core.enable_tenant_isolation('core.event_household_heads');
SELECT core.enable_instance_scope('core.event_household_heads', ARRAY['SELECT', 'INSERT', 'UPDATE']);
