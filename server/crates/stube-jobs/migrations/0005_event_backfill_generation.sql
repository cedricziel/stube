-- core/jobs migration 5: fence restarted snapshot backfills (jobs-and-events D12).
-- Rollback: restore the pre-upgrade database backup and run the previous binary;
-- see openspec/changes/jobs-and-events/design.md#migration-plan.

ALTER TABLE core.event_lanes
  ADD COLUMN backfill_generation bigint NOT NULL DEFAULT 0
    CHECK (backfill_generation >= 0);
