-- core/search migration 6: near titles (search-fuzzy-titles).
--
-- A query that finds little also looks for titles that nearly match it: a slipped key, or
-- a word inside a longer one (`vertrag` in `Mietvertrag`). That uses the trigram extension
-- `pg_trgm` and a GIN index on `core.search_trigram_text(title)`, the title with
-- separators folded, lower-cased and letters folded as for words. One definition serves the
-- index and the query, so they cannot drift apart.
--
-- `pg_trgm` is a trusted extension (PostgreSQL 13 and later): the database role needs only
-- CREATE on the database. If it has not, or the extension is not installed on the server,
-- `core.search_ensure_trigram()` returns false and the migration still succeeds: search then
-- answers from words alone. The server calls the function at every start, so an extension
-- installed later, or a database restored from a backup (a restore leaves the index out, as
-- a schema-filtered dump cannot carry the extension it needs), gets it at the next start
-- with no step by hand.
--
-- The caller sets `search_path` to `core, public`, where the extension and so its operator
-- class are found whether this migration created it (in `core`) or an operator did.
--
-- Rollback: DROP INDEX core.search_documents_title_trgm;
--           DROP FUNCTION core.search_ensure_trigram();
--           DROP FUNCTION core.search_trigram_text(text);
-- The extension itself may stay.

CREATE FUNCTION core.search_trigram_text(t text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT core.search_letters(lower(core.search_fold(t)))
$fn$;

CREATE FUNCTION core.search_ensure_trigram() RETURNS boolean
  LANGUAGE plpgsql AS $fn$
BEGIN
  CREATE EXTENSION IF NOT EXISTS pg_trgm;
  CREATE INDEX IF NOT EXISTS search_documents_title_trgm
    ON core.search_documents USING gin (core.search_trigram_text(title) gin_trgm_ops);
  RETURN true;
EXCEPTION WHEN OTHERS THEN
  RAISE WARNING 'search: near-title matching is off, pg_trgm is not usable (SQLSTATE %)', SQLSTATE;
  RETURN false;
END
$fn$;

SELECT core.search_ensure_trigram();
