ALTER TABLE m_music.artwork
  ADD COLUMN error_code text CHECK (error_code IS NULL OR error_code = 'artwork-unreadable');
