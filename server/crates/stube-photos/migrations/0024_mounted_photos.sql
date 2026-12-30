-- photos migration 24: which photos in mounted folders were tried, and how often. No job is
-- queued per mounted file; one job per household works through these rows.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.
ALTER TABLE assets
  ADD COLUMN tried_at timestamptz,
  -- Reads begun since the last good one, without those a disk gave no answer to.
  ADD COLUMN read_attempts smallint NOT NULL DEFAULT 0;
CREATE INDEX assets_mounted_unread
  ON assets (household_id, tried_at NULLS FIRST, taken_local DESC, id)
  WHERE state = 'pending' AND origin = 'external' AND kind = 'photo' AND trashed_at IS NULL;
