-- core/search migration 4: the last word of a query matches as a prefix
-- (search-prefix-last-word).
--
-- `core.search_match_query` is the one definition of what a query matches: the folded
-- whole-word query, or, where the person is typing a last word, the rest of the query
-- and that word as a prefix (`word:*`, on the `simple` vectors). The caller splits the
-- query (`prefix.rs`); the lexical, facet and snippet statements call this function, so
-- results, counts and highlights cannot differ.
--
-- Rollback: drop both functions; nothing else changed.

CREATE FUNCTION core.search_whole_query(cfg regconfig, q text) RETURNS tsquery
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT websearch_to_tsquery(cfg, core.search_fold_query(q))
      || websearch_to_tsquery('simple', core.search_fold_query(q))
$fn$;

-- `word` is quoted as a tsquery lexeme, so whatever it holds is a word and never syntax.
CREATE FUNCTION core.search_match_query(cfg regconfig, q text, rest text, word text)
  RETURNS tsquery
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $fn$
  SELECT CASE WHEN word = '' THEN core.search_whole_query(cfg, q)
         ELSE core.search_whole_query(cfg, q)
              || (core.search_whole_query(cfg, rest)
                  && to_tsquery('simple',
                       '''' || replace(replace(word, E'\\', E'\\\\'), '''', '''''') || ''':*'))
         END
$fn$;
