# Design

## D1. One fold, in SQL, used by both sides

`core.search_fold(text)` maps every ASCII punctuation character except `'` to a space with `translate`. `translate` needs no locale (a character class like `[[:alnum:]]` follows the database locale and would cut `Grüße` in a `C` database) and no regular expression, so it is cheap on a megabyte of body. The set is `. _ / \ : ; , + @ # & = ~ | ( ) [ ] { } < > ! ? * % $ ^`, the backtick, `-` and `"`. Non-ASCII punctuation is left to PostgreSQL's parser, which already splits it.

`core.search_fold_query(text)` keeps what `websearch_to_tsquery` reads as syntax: the double quote, and a hyphen that starts a term (`-word`). Steps: mark such hyphens, wrap each marked bare term in quotes so that `-pdf.txt` becomes `-"pdf.txt"`, translate the separators (a quoted phrase splits like the index), turn the marks back into `-`. A hyphen inside a word (`steuer-2026`) is a separator.

`core.search_tsv(cfg, title, body)` is the weighted vector the drain used to build inline (title A in the document language, body C, title B and body D in `simple`), now over folded text. The drain and the refold job call it, so there is one definition.

## D2. The old way stays reachable until a row is rewritten

`core.search_documents.fold` is 1 for a row indexed the old way (the default for existing rows, instant to add) and 2 for a folded row. The lexical and facet statements match `fold >= 2` rows with the folded query and `fold < 2` rows with the query as typed, and rank each with its own query. The planner reduces the pair to one index scan when both queries are equal, and to two bitmap scans otherwise; measured, no slower.

## D3. The refold job

`core.search-refold`, recurring `*/5 * * * *`, per household, lease 300 s. Each transaction locks up to 500 `fold < 2` rows (`FOR UPDATE SKIP LOCKED`, so a drain and a second run never wait on it) and rewrites `tsv` and `fold`. A body PostgreSQL refuses as a vector after folding gets the drain's fallback: truncated to 64 KiB, then title only, so one document cannot hold the run. The job completes in the transaction that finds no row left. Idle cost: one lookup on the partial index, 0.03 ms.

When the rewrite is done the job starts one reindex run (`requested_by` the nil UUID marks it as no person's) unless one is queued or running; a household that already has such a run gets none. That run is what brings back an object whose submission failed on NUL, and it is a plain reindex: the old documents stay searchable until its sweep.

## D4. Ranking

`lower(title) = lower(btrim(query))` sorts first, then `ts_rank_cd`, then `updated_at`. Without it `Stromrechnung.pdf` and the longer `Stromrechnung.pdf.bak` tie on rank and the newer, wrong one wins.

## Rollback

Drop the index, the column and the functions. Rows already rewritten lack the old file-name tokens, so run a reindex after a downgrade.
