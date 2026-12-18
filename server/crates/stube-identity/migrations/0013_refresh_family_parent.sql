-- A `stube-web` refresh family that began as a handoff from the General app
-- names the app family it came from (client-architecture amendment I7).
-- Revoking the parent revokes its linked children; a deleted parent takes
-- them along.
ALTER TABLE refresh_families ADD COLUMN parent_sid uuid REFERENCES refresh_families ON DELETE CASCADE;
CREATE INDEX refresh_families_parent ON refresh_families (parent_sid) WHERE parent_sid IS NOT NULL;
