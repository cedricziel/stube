-- Between which times an event can happen, so that a question about one week does not
-- read every event. A row that is not indexed yet is always read. The daily job
-- calendar.index fills old rows.
-- Rollback: drop the three columns. They only repeat what the payload says.
ALTER TABLE events
    ADD COLUMN first_start timestamptz,
    ADD COLUMN last_end timestamptz,
    ADD COLUMN indexed boolean NOT NULL DEFAULT false;
