-- Whether a person hides a calendar, for themselves only. A row can now be there for that
-- alone, without a colour of their own.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. Export newer events first.
ALTER TABLE calendar_display
    ALTER COLUMN colour DROP NOT NULL,
    ADD COLUMN hidden boolean NOT NULL DEFAULT false;
