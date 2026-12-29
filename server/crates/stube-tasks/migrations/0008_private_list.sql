-- Each member gets a private list, which `stube_sdk::collections` makes through the view.
-- No row is rewritten. Deleting a private list deletes its tasks.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it.
ALTER TABLE lists
    ADD COLUMN left_at timestamptz,
    ALTER COLUMN name SET DEFAULT 'Private';
CREATE UNIQUE INDEX lists_private ON lists (household_id, account_id)
    WHERE account_id IS NOT NULL AND NOT added;
CREATE VIEW private_lists WITH (security_invoker = true) AS
    SELECT household_id, id, account_id, left_at FROM lists
    WHERE account_id IS NOT NULL AND NOT added;
ALTER TABLE shopping_items
    DROP CONSTRAINT shopping_items_household_id_list_id_fkey,
    ADD FOREIGN KEY (household_id, list_id) REFERENCES lists (household_id, id)
        ON DELETE CASCADE;
ALTER TABLE chores
    DROP CONSTRAINT chores_household_id_list_id_fkey,
    ADD FOREIGN KEY (household_id, list_id) REFERENCES lists (household_id, id)
        ON DELETE CASCADE;
