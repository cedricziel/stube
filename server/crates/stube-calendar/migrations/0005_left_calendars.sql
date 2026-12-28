-- When the owner of a private calendar left the household. Nobody can read it then, and it
-- is deleted after 30 days.
-- Rollback: drop the column. Calendars of people who left would then stay.
ALTER TABLE calendars ADD COLUMN left_at timestamptz;
