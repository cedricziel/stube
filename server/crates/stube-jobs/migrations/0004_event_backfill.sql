-- core/jobs migration 4: snapshot backfill state on delivery lanes (jobs-and-events
-- D12). A lane in backfill is not delivered to until its snapshot is complete.

ALTER TABLE core.event_lanes
  ADD COLUMN backfill_state text NOT NULL DEFAULT 'none'
    CHECK (backfill_state IN ('none', 'pending', 'running')),
  ADD COLUMN backfill_from bigint,
  ADD COLUMN backfill_cursor text;
