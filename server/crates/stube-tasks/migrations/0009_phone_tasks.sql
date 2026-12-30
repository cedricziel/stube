-- What a phone wrote about a task, with the notes, reminders and links that Stube does not
-- show. A task that no phone has written has no row here, so no existing row is rewritten.
-- One table for both kinds makes sure that a list has each file name and UID once.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. What phones wrote since the upgrade is lost, so export first.
CREATE TABLE phone_tasks (
    household_id uuid NOT NULL,
    list_id uuid NOT NULL,
    href text NOT NULL,
    uid text NOT NULL,
    ical text NOT NULL,
    -- What lists have to know of it without reading it: whether it says more than the web
    -- shows, and whether it repeats in a way that only a phone can go on with.
    has_more boolean NOT NULL,
    repeats boolean NOT NULL,
    item_id uuid,
    chore_id uuid,
    PRIMARY KEY (household_id, list_id, href),
    UNIQUE (household_id, list_id, uid),
    UNIQUE (household_id, item_id),
    UNIQUE (household_id, chore_id),
    CHECK ((item_id IS NULL) <> (chore_id IS NULL)),
    FOREIGN KEY (household_id, list_id) REFERENCES lists (household_id, id) ON DELETE CASCADE,
    -- A task that moves gets another ID.
    FOREIGN KEY (household_id, item_id) REFERENCES shopping_items (household_id, id)
        ON UPDATE CASCADE ON DELETE CASCADE,
    FOREIGN KEY (household_id, chore_id) REFERENCES chores (household_id, id)
        ON UPDATE CASCADE ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('phone_tasks'::regclass);
