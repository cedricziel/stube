# Proposal

## Why

A family types `Mietvertag` and finds nothing, or `vertrag` and does not find `Mietvertrag.pdf`: German joins words, so the word they remember is often the middle of a name, and a slipped key is a miss. Measured on a test instance with 120 files and 80 photos, both searches came back empty although the file was there.

## What Changes

- For a query of at least four letters the core adds **titles** after the word hits: one that contains the query inside a longer word (`vertrag` in `Mietvertrag`) when fewer than five word hits exist, and one with a misspelled word (every query word is a title word or a slip of one: one wrong, missing or swapped letter in a word of six or seven letters, two from eight, none in shorter words or numbers; `Mietvertag`, `Rechnug 2026`) only when there is neither a word hit nor a title that contains the query. Only hits the caller may view are counted, after authorization. Letters are folded as for words (`Kuendigung` finds `Kündigung`).
- These hits come after every word hit and a title equal to the query; they never replace or reorder them. A search that finds five or more documents shows none of the contained ones.
- Titles only: a body is never matched this way. A query with a quoted phrase or an excluded word (`-draft`) is exact intent and gets none.
- The same authorization, filters and facets apply as for any hit; while fuzzy hits are present the facet counts cover the documents shown, not the household (`facets_exact` is false), as in hybrid search.
- Migration `0007_search_fuzzy_titles` creates `core.search_trigram_text`, and `core.search_ensure_trigram()`, which creates `pg_trgm` and a trigram index on titles and **returns false instead of failing** when the role may not (or the extension is not installed). The server starts and search answers from words alone then; an operator can call the function after installing the extension. A fuzzy query that errors is skipped with a warning that never contains the query.
- Schema only; rollback is in the file.

## Capabilities

### Modified Capabilities

- `search`: ADDED requirements on `search-and-activity` (the base spec is not archived yet).

## Impact

- **Who benefits:** every household, in the launcher, Files and Photos (a photo's title is its file name).
- **Smallest outcome:** `Mietvertag` and `vertrag` find `Mietvertrag.pdf` when little else matches.
- **Owner: core**, `stube-search`; no module changes.
- **Measured** (PostgreSQL 19 as shipped, non-superuser role with `CREATE` on the database; 100 000 synthetic titles): `CREATE EXTENSION pg_trgm` works for that role; trigram index 5.6 MB next to a 6.3 MB table, built in 0.5 s; a typo query 2 ms, a query matching 5 000 titles 46 ms, one matching nothing 0.2 ms. Without `CREATE` on the database the statement fails with SQLSTATE 42501, which the function catches.
- **Not measured:** real titles; the cost on a very large household.

## Non-goals

- Body text, people, places or albums; a distance setting; typo tolerance for queries of three letters or fewer (the start of a word is already found while typing).
- Counting fuzzy hits in the exact facet counts.
- Re-checking pg_trgm at runtime: a household that installs it later calls `core.search_ensure_trigram()` once.
