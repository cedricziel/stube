-- A list can belong to one person. Its tasks are then only for them, so everything that is
-- for the whole household reads `household_lists`. No row is rewritten: every list of today
-- has no owner and stays the household's.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it.
ALTER TABLE lists
    ADD COLUMN account_id uuid,
    ADD COLUMN added boolean NOT NULL DEFAULT false,
    ADD CHECK (legacy IS NULL OR (account_id IS NULL AND NOT added));
CREATE VIEW household_lists WITH (security_invoker = true) AS
    SELECT * FROM lists WHERE account_id IS NULL AND NOT added;
