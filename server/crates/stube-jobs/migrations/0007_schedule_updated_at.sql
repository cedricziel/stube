-- core/jobs migration 7: when a schedule was last written, so a module purge keeps the
-- schedules made after it (jobs-and-events D9). Forward-only.
-- Rollback: ALTER TABLE core.job_schedules DROP COLUMN updated_at;

ALTER TABLE core.job_schedules ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now();
