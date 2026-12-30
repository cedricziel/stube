-- The entry "Birthdays" of each person: its ID, and whether and in which colour they see it. It
-- holds nothing about a contact. `private_id` is their private calendar: the entry goes with it.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. Export newer events first.
CREATE TABLE birthdays (
    household_id uuid NOT NULL,
    private_id uuid NOT NULL,
    id uuid NOT NULL,
    hidden boolean NOT NULL DEFAULT false,
    colour text, -- null: pink
    PRIMARY KEY (household_id, private_id),
    UNIQUE (household_id, id),
    FOREIGN KEY (household_id, private_id) REFERENCES calendars (household_id, id)
        ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('birthdays');
