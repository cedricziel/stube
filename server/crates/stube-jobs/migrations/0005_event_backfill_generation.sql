-- core/jobs migration 5: fence restarted snapshot backfills (jobs-and-events D12).
-- Rollback: stop all backfill workers, then drop this column before reverting code.

ALTER TABLE core.event_lanes
  ADD COLUMN backfill_generation bigint NOT NULL DEFAULT 0
    CHECK (backfill_generation >= 0);
