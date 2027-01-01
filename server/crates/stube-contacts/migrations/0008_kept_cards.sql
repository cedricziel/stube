-- Deleted contacts and replaced versions, kept for 30 days so that a person can bring one
-- back. A table of its own, because every read of cards would otherwise have to leave kept
-- rows out. The book goes with the foreign key, and seen_by names who saw an added book when
-- the row was kept. No existing row changes.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. Kept contacts are lost after the rollback, so export what
-- is needed before.
CREATE TABLE kept_cards (
    household_id uuid NOT NULL,
    id uuid NOT NULL, -- UUIDv7, the deletion
    book_id uuid, -- null: Household
    card_id uuid, -- the contact that it was, null: search never saw it
    href text NOT NULL,
    uid text NOT NULL,
    payload text NOT NULL, -- with its photo
    summary jsonb, -- the name for the list
    revision bigint NOT NULL,
    reason text NOT NULL CHECK (reason IN ('deleted','replaced')),
    seen_by uuid[], -- null: whoever may change the book
    kept_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, id),
    FOREIGN KEY (household_id, book_id) REFERENCES books (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('kept_cards');
CREATE INDEX kept_cards_by_book ON kept_cards (household_id, book_id, id);
CREATE INDEX kept_cards_by_uid ON kept_cards (household_id, uid);
