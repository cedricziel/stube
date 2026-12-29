-- What search needs of an event: a number that grows with every change, because an ETag has no
-- order. `unsearched` marks events of an import until a job has told search about them, so
-- that nobody waits for thousands of them.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it. Export newer events first.
ALTER TABLE events
    ADD COLUMN revision bigint NOT NULL DEFAULT 0,
    ADD COLUMN unsearched boolean NOT NULL DEFAULT false;
CREATE INDEX events_unsearched ON events (household_id, id) WHERE unsearched;
