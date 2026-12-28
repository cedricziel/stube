-- What a list and a search need of a card, without its photo. Null for a card that was
-- stored before this column; the first list fills it in.
-- Roll back by restoring the pre-migration backup after exporting any newer contacts.
ALTER TABLE cards ADD COLUMN summary jsonb;
