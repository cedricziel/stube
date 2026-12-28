-- The calendars that a household has. An event without a calendar is in the shared one,
-- so no event is rewritten.
-- Rollback: restore the pre-upgrade backup and start the previous binary.
CREATE TABLE calendars (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    account_id uuid, -- null: the shared calendar
    PRIMARY KEY (household_id, id),
    UNIQUE NULLS NOT DISTINCT (household_id, account_id)
);
SELECT core.enable_tenant_isolation('calendars');
