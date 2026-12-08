-- core/search migration 2: a tombstone remembers the kind of the object it blocks, so a
-- module purge can find the tombstones its module left (search-and-activity D9).
--
-- Rows written before this migration keep an empty kind; the tombstone expiry removes
-- them, and no query filters on it.
ALTER TABLE core.search_tombstones ADD COLUMN kind text NOT NULL DEFAULT '';
