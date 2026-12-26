-- core/search migration 3: words in a name are found across `.`, `_`, `-` and similar
-- separators (search-names-findable).
--
-- PostgreSQL's default parser reads `Mietvertrag.txt` as one file token, so a search for
-- `Mietvertrag` never matched it. The index and the query now both turn separators into
-- spaces with the functions below, so they cannot drift apart, and `fold` says which
-- way a row was indexed: 1 for the old way, 2 for the folded way. A query matches rows
-- of version 1 the old way until the recurring `core.search-refold` job has rewritten
-- them, so search stays usable while it runs.
--
-- Rollback: drop the index, the column and the three functions. Rows already refolded
-- then lack the old file-name tokens, so run a reindex (`POST /api/v1/search/reindex`)
-- after a downgrade to restore them.

-- ASCII punctuation except the apostrophe; the double quote and the hyphen are included
-- because a document has no query syntax.
CREATE FUNCTION core.search_fold(t text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT translate(t, s.chars, repeat(' ', length(s.chars)))
  FROM (SELECT E'._/\\:;,+@#&=~|()[]{}<>!?*%$^`-"' AS chars) s
$fn$;

-- The same for a query in `websearch_to_tsquery` syntax: the double quote stays, and so
-- does a hyphen that starts a term (`-word` excludes it). A negated term becomes a
-- negated phrase first, so `-pdf.txt` excludes the name `pdf.txt` and does not leave
-- `txt` as a required word.
CREATE FUNCTION core.search_fold_query(q text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT replace(
           translate(
             regexp_replace(
               regexp_replace(q, E'(^|[[:space:]])-([^[:space:]-])', E'\\1' || chr(1) || E'\\2', 'g'),
               chr(1) || E'([^[:space:]"]+)', chr(1) || E'"\\1"', 'g'),
             s.chars, repeat(' ', length(s.chars))),
           chr(1), '-')
  FROM (SELECT E'._/\\:;,+@#&=~|()[]{}<>!?*%$^`-' AS chars) s
$fn$;

-- The weighted vector of a document: title and body in the document's language and in
-- `simple`, over folded text. One definition for the drain and for the refold job.
CREATE FUNCTION core.search_tsv(cfg regconfig, title text, body text) RETURNS tsvector
  LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $fn$
  SELECT setweight(to_tsvector(cfg, core.search_fold(title)), 'A')
      || setweight(to_tsvector(cfg, core.search_fold(body)), 'C')
      || setweight(to_tsvector('simple', core.search_fold(title)), 'B')
      || setweight(to_tsvector('simple', core.search_fold(body)), 'D')
$fn$;

ALTER TABLE core.search_documents ADD COLUMN fold smallint NOT NULL DEFAULT 1;

-- The rows the refold job still has to rewrite; empty once it is done.
CREATE INDEX search_documents_unfolded ON core.search_documents (household_id) WHERE fold < 2;
