-- core/jobs migration 1: the job queue and recurring schedules (jobs-and-events D1).
-- household_id NULL marks an instance job (R17); RLS comes only from the core helpers.

CREATE TYPE core.job_state AS ENUM
  ('scheduled', 'pending', 'running', 'succeeded', 'dead', 'cancelled');

CREATE TABLE core.jobs (
  id               uuid PRIMARY KEY,
  household_id     uuid REFERENCES core.households (id) ON DELETE CASCADE,
  queue            text NOT NULL,
  kind             text NOT NULL,
  module           text NOT NULL,
  payload          jsonb NOT NULL,
  priority         smallint NOT NULL DEFAULT 0 CHECK (priority BETWEEN -1 AND 1),
  vstart           bigint NOT NULL DEFAULT 0,
  state            core.job_state NOT NULL,
  attempt          integer NOT NULL DEFAULT 0,
  max_attempts     integer NOT NULL DEFAULT 10,
  run_at           timestamptz NOT NULL DEFAULT now(),
  dedup_key        text,
  schedule_id      uuid,
  claim_token      uuid,
  -- Not indexed, so heartbeats stay HOT updates.
  lease_expires_at timestamptz,
  cancel_requested boolean NOT NULL DEFAULT false,
  error_code       text CHECK (error_code ~ '^[a-z][a-z0-9-]{0,63}$'),
  created_at       timestamptz NOT NULL DEFAULT now(),
  updated_at       timestamptz NOT NULL DEFAULT now(),
  finished_at      timestamptz
) WITH (fillfactor = 70, autovacuum_vacuum_scale_factor = 0.02);
CREATE INDEX jobs_claim ON core.jobs (queue, vstart, priority DESC, id) WHERE state = 'pending';
-- NULLS LAST (vstart is NOT NULL, so the order is the same) keeps a backward scan of
-- jobs_claim from matching the bucket tail lookup's ORDER BY: with one household's
-- backlog in the statistics, the planner would otherwise filter jobs_claim and walk
-- every pending row of the queue for an idle household.
CREATE INDEX jobs_bucket ON core.jobs (queue, household_id, priority, vstart DESC NULLS LAST)
  WHERE state = 'pending';
CREATE INDEX jobs_due ON core.jobs (run_at) WHERE state = 'scheduled';
CREATE INDEX jobs_running ON core.jobs (queue) WHERE state = 'running';
CREATE INDEX jobs_admin ON core.jobs (household_id, state, created_at DESC);
CREATE UNIQUE INDEX jobs_dedup ON core.jobs (household_id, kind, dedup_key) NULLS NOT DISTINCT
  WHERE dedup_key IS NOT NULL AND state IN ('scheduled', 'pending');

CREATE TABLE core.job_schedules (
  id            uuid PRIMARY KEY,
  household_id  uuid REFERENCES core.households (id) ON DELETE CASCADE,
  module        text NOT NULL,
  name          text NOT NULL,
  kind          text NOT NULL,
  payload       jsonb NOT NULL,
  cron          text NOT NULL,
  timezone      text NOT NULL DEFAULT 'UTC',
  -- Fans out over households; only on instance schedules (household_id NULL).
  per_household boolean NOT NULL DEFAULT false
    CHECK (NOT per_household OR household_id IS NULL),
  next_run_at   timestamptz NOT NULL,
  enabled       boolean NOT NULL DEFAULT true,
  UNIQUE NULLS NOT DISTINCT (household_id, name)
);

SELECT core.enable_tenant_isolation('core.jobs');
SELECT core.enable_instance_scope('core.jobs', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
SELECT core.enable_tenant_isolation('core.job_schedules');
SELECT core.enable_instance_scope('core.job_schedules', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);
