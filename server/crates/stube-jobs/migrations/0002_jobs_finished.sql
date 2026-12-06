-- core/jobs migration 2: an index for core.prune, so each 1,000-row batch is an index
-- range scan, not a scan of every job (D5, short transactions for the D7 horizon).
CREATE INDEX jobs_finished ON core.jobs (finished_at)
  WHERE state IN ('succeeded', 'cancelled', 'dead');
