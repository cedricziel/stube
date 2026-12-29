-- What search needs of a card: an ID, and a number that grows with every change. A phone names
-- a card, so its name can hold a person's name, and an ETag has no order.
-- A card that was stored before has no ID until it changes or the search index is built.
-- Roll back by restoring the pre-migration backup after exporting any newer contacts.
ALTER TABLE cards
    ADD COLUMN id uuid,
    ADD COLUMN revision bigint NOT NULL DEFAULT 0,
    ADD UNIQUE (household_id, id);
