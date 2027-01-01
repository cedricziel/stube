-- Deleted events and replaced versions, kept for 30 days so that a person can bring one
-- back. A table of its own, because every read of events would otherwise have to leave kept
-- rows out. The calendar goes with the foreign key, and seen_by names who saw an added
-- calendar when the row was kept. No existing row changes.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. Kept events are lost with the rollback.
CREATE TABLE kept_events (
    household_id uuid NOT NULL,
    id uuid NOT NULL, -- UUIDv7, the deletion
    calendar_id uuid, -- null: Household
    event_id uuid, -- the event that it was, null: search never saw it
    href text NOT NULL,
    uid text NOT NULL,
    payload text NOT NULL,
    summary jsonb, -- the name and day for the list
    revision bigint NOT NULL,
    reason text NOT NULL CHECK (reason IN ('deleted','replaced')),
    seen_by uuid[], -- null: whoever may change the calendar
    kept_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, id),
    FOREIGN KEY (household_id, calendar_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('kept_events');
CREATE INDEX kept_events_by_calendar ON kept_events (household_id, calendar_id, id);
CREATE INDEX kept_events_by_uid ON kept_events (household_id, uid);
