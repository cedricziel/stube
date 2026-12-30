-- music migration 7: which tracks lie in a mounted folder, and which of those are still to be
-- read. No job is queued per mounted file; one job per household works through these rows.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.
ALTER TABLE tracks
  -- 'managed' or 'external' as Files says; null for a row from before this migration.
  ADD COLUMN origin text,
  -- Is in the library and is to be read once more.
  ADD COLUMN reread boolean NOT NULL DEFAULT false,
  ADD COLUMN tried_at timestamptz,
  -- Reads begun since the last good one, without those a disk gave no answer to.
  ADD COLUMN read_attempts smallint NOT NULL DEFAULT 0;
CREATE INDEX tracks_unread ON tracks (household_id, tried_at NULLS FIRST, folder_id, file_id)
  WHERE (state = 'pending' OR reread) AND trashed_at IS NULL AND origin IS DISTINCT FROM 'managed';
