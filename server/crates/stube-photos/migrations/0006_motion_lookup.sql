-- photos migration 6: the motion read finds a still's clip by `motion_of`. Partial, so it holds
-- only paired clips; deliberately not unique (a uniqueness rule is a later decision).
-- Forward-only; the rollback is `DROP INDEX m_photos.assets_motion_of`.
CREATE INDEX assets_motion_of ON assets (household_id, motion_of)
  WHERE motion_of IS NOT NULL AND trashed_at IS NULL;
