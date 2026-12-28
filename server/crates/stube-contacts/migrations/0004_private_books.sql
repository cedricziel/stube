-- The address books that a household has: a shared one, and a private one for each member. A
-- card without a book stays in the shared one, so no card is rewritten. Names and UIDs are
-- unique in one book only: a rule for the household would tell one member what another has.
-- Rollback: restore the pre-upgrade backup and start the previous binary. That binary would
-- show private contacts to everyone. It refuses a schema that is newer than it.
CREATE TABLE books (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    account_id uuid, -- null: the shared book
    left_at timestamptz, -- when the owner of a private book left the household
    PRIMARY KEY (household_id, id),
    UNIQUE NULLS NOT DISTINCT (household_id, account_id)
);
SELECT core.enable_tenant_isolation('books');
ALTER TABLE cards
    ADD COLUMN book_id uuid, -- null: the shared book
    DROP CONSTRAINT cards_pkey,
    DROP CONSTRAINT cards_household_id_uid_key,
    ADD UNIQUE NULLS NOT DISTINCT (household_id, href, book_id),
    ADD UNIQUE NULLS NOT DISTINCT (household_id, uid, book_id),
    ADD FOREIGN KEY (household_id, book_id) REFERENCES books (household_id, id)
        ON DELETE CASCADE;
