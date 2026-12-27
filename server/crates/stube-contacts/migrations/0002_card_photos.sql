-- A card may carry its photo inline. Rows are only checked, never rewritten.
-- Roll back by restoring the pre-migration backup after exporting any newer contacts.
ALTER TABLE cards
    DROP CONSTRAINT cards_payload_check,
    ADD CONSTRAINT cards_payload_check CHECK (octet_length(payload) BETWEEN 1 AND 1048576);
