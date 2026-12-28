-- Each member gets a private calendar. An event without a calendar stays in the shared one,
-- so no event is rewritten. Names and UIDs are unique in one calendar only: a rule for the
-- household would tell one member what another has.
-- Rollback: restore the pre-upgrade backup and start the previous binary. That binary would
-- show private events to everyone. It refuses a schema that is newer than it.
ALTER TABLE events
    ADD COLUMN calendar_id uuid, -- null: the shared calendar
    DROP CONSTRAINT events_household_id_href_key,
    DROP CONSTRAINT events_household_id_uid_key,
    ADD UNIQUE NULLS NOT DISTINCT (household_id, calendar_id, href),
    ADD UNIQUE NULLS NOT DISTINCT (household_id, calendar_id, uid),
    ADD FOREIGN KEY (household_id, calendar_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE;
