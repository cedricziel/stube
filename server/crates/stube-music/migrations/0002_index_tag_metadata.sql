ALTER TABLE m_music.tracks
  ADD COLUMN tag_metadata jsonb NOT NULL DEFAULT '{}'::jsonb;
