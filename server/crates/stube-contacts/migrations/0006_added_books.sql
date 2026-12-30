-- Address books that a person adds. Their rows are marked, and the view shows only the others:
-- the shared one and one private one for each member. No contact and no row is rewritten.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. Export what was added since the backup first.
ALTER TABLE books
    ADD COLUMN added boolean NOT NULL DEFAULT false,
    ADD COLUMN name text,
    ADD COLUMN deleted_at timestamptz,
    ADD CHECK (added = (name IS NOT NULL)),
    ADD CHECK (added OR deleted_at IS NULL),
    DROP CONSTRAINT books_household_id_account_id_key;
CREATE UNIQUE INDEX books_default ON books (household_id, account_id)
    NULLS NOT DISTINCT WHERE NOT added;
CREATE VIEW default_books WITH (security_invoker = true) AS
    SELECT household_id, id, account_id, left_at FROM books WHERE NOT added;
