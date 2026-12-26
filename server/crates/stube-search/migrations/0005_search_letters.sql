-- core/search migration 5: spellings of a letter and forms of a word match without a
-- setting (search-language-letters).
--
-- Documents are indexed with `core.search_tsv3`, queries are built by
-- `core.search_whole_query3` / `core.search_match_query3`, and both fold the lexemes the
-- stemmers return with `core.search_letters`: `ä ö ü` and `ae oe ue` and the plain vowel are
-- one letter, `ß` and `ss` are one, other Latin accents go. `ue` after `a`, `e` or `q` keeps
-- its letters (`Steuer`, `Frauen`, `neue`, `Quelle`). The fold runs after stemming, never
-- before it, so `Steuer` and `Steuern` still reach the same stem.
--
-- A configuration of `simple` (the default) means: German and English stemmers and the
-- exact words together. Any other configuration keeps its own stemmer and the exact words.
--
-- `fold = 3` marks a row built this way; the refold job rewrites the rows of `fold < 3`
-- from their stored title and body, and until then a row is matched the way it was
-- indexed (the functions of migrations 3 and 4 stay for that).
--
-- Rollback: drop the index `search_documents_refold`, recreate
--   CREATE INDEX search_documents_unfolded ON core.search_documents (household_id) WHERE fold < 2;
-- and drop the functions below. Rows already rewritten (`fold = 3`) then match as `fold = 2`
-- rows do not: set them back with `UPDATE core.search_documents SET fold = 2` and run a
-- reindex (`POST /api/v1/search/reindex`).

CREATE FUNCTION core.search_letters(t text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT regexp_replace(
           regexp_replace(
             translate(replace(replace(t, 'ß', 'ss'), 'ẞ', 'ss'),
                       'äÄöÖüÜáàâãåÁÀÂÃÅéèêëÉÈÊËíìîïÍÌÎÏóòôõÓÒÔÕúùûÚÙÛýÿÝñÑçÇ',
                       'aaoouuaaaaaaaaaaeeeeeeeeiiiiiiiioooooooouuuuuuyyynncc'),
             '([ao])e', '\1', 'g'),
           '(?<![aeq])ue', 'u', 'g')
$fn$;

-- The lexemes of a vector, folded. Positions and weights are kept; lexemes that become
-- equal merge.
CREATE FUNCTION core.search_vector_letters(v tsvector) RETURNS tsvector
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT core.search_letters(v::text)::tsvector
$fn$;

CREATE FUNCTION core.search_query_letters(q tsquery) RETURNS tsquery
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT core.search_letters(q::text)::tsquery
$fn$;

-- The weighted vector of a document: title and body stemmed (by the German and the English
-- stemmer for `simple`, by `cfg` otherwise) and as the exact words, letters folded.
CREATE FUNCTION core.search_tsv3(cfg regconfig, title text, body text) RETURNS tsvector
  LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $fn$
  SELECT core.search_vector_letters(
    CASE WHEN cfg = 'simple'::regconfig THEN
           setweight(to_tsvector('german', core.search_fold(title)), 'A')
        || setweight(to_tsvector('english', core.search_fold(title)), 'A')
        || setweight(to_tsvector('german', core.search_fold(body)), 'C')
        || setweight(to_tsvector('english', core.search_fold(body)), 'C')
         ELSE
           setweight(to_tsvector(cfg, core.search_fold(title)), 'A')
        || setweight(to_tsvector(cfg, core.search_fold(body)), 'C')
    END
    || setweight(to_tsvector('simple', core.search_fold(title)), 'B')
    || setweight(to_tsvector('simple', core.search_fold(body)), 'D'))
$fn$;

CREATE FUNCTION core.search_whole_query3(cfg regconfig, q text) RETURNS tsquery
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT core.search_query_letters(
    CASE WHEN cfg = 'simple'::regconfig THEN
           websearch_to_tsquery('simple', core.search_fold_query(q))
        || websearch_to_tsquery('german', core.search_fold_query(q))
        || websearch_to_tsquery('english', core.search_fold_query(q))
         ELSE
           websearch_to_tsquery(cfg, core.search_fold_query(q))
        || websearch_to_tsquery('simple', core.search_fold_query(q))
    END)
$fn$;

-- As `core.search_match_query`, over the folded vectors; the prefix word is folded too.
CREATE FUNCTION core.search_match_query3(cfg regconfig, q text, rest text, word text)
  RETURNS tsquery
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT CASE WHEN word = '' THEN core.search_whole_query3(cfg, q)
         ELSE core.search_whole_query3(cfg, q)
              || (core.search_whole_query3(cfg, rest)
                  && core.search_query_letters(to_tsquery('simple',
                       '''' || replace(replace(word, E'\\', E'\\\\'), '''', '''''') || ''':*')))
         END
$fn$;

-- The rows the refold job still has to rewrite; empty once it is done.
CREATE INDEX search_documents_refold ON core.search_documents (household_id) WHERE fold < 3;
DROP INDEX core.search_documents_unfolded;
