-- The birthday of each contact beside its summary, so that no list reads whole cards:
-- YYYY-MM-DD, --MM-DD when the year is not known, and empty for none. Null for a card that was
-- stored before this column; the first list of birthdays fills it in. No ETag changes.
-- Roll back by restoring the pre-migration backup after exporting any newer contacts.
ALTER TABLE cards ADD COLUMN birthday text;
