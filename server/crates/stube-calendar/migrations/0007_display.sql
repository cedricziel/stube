-- The colour that a person chose for a calendar, for themselves only. `private_id` is their
-- private calendar: the choice goes with it when the account is deleted, or 30 days after
-- they left.
-- Rollback: drop the table. Everyone then sees each calendar in its own colour.
CREATE TABLE calendar_display (
    household_id uuid NOT NULL,
    private_id uuid NOT NULL,
    calendar_id uuid NOT NULL,
    colour text NOT NULL,
    PRIMARY KEY (household_id, private_id, calendar_id),
    FOREIGN KEY (household_id, private_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (household_id, calendar_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('calendar_display');
