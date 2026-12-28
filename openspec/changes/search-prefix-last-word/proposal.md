# Proposal

## Why

A person typing `mietver` for `Mietvertrag.txt` finds nothing until the whole word is typed. The launcher searches while the person types, so every keystroke before the last one answers "no results". Prefix matching on the last word is the smallest change that makes typing a name work.

## What Changes

- The last word of a query also matches as a prefix (`mietver` finds `Mietvertrag.txt`), from three characters. The rest of the query still has to match as whole words (`txt mietver`).
- No prefix where the person is not typing a word: the query ends with a space or a closing quote, the word is inside an open quote, follows `or`, or is excluded (`-miet` excludes the word `miet`, not everything that starts with it).
- Whole-word matches rank before prefix-only matches, and a document titled like the query stays first. Prefix-only matches are ordered by `updated_at`; they are not ranked by `ts_rank_cd`.
- The prefix word reaches the database as a quoted tsquery lexeme, never as query syntax (`miet:*`, `&`, `|`, `!`, `\`, `'`, quotes, emoji and punctuation-only input are plain words or no query).
- Facet counts, Files search in a folder, global search and snippets use one SQL definition (`core.search_match_query`), so counts and results agree.
- The lexical and facet statements build their queries once (`OFFSET 0` on the subquery). Before, the planner pulled the subquery up and rebuilt the query for every row.
- Migration `0004_search_prefix`: two functions. Schema only; rollback is in the file (drop both).

## Capabilities

### Modified Capabilities

- `search`: one ADDED requirement on `search-and-activity` (the base spec is not archived yet).

## Impact

- **Who benefits:** everyone who types a name into the launcher or calls the search API with a partial word.
- **Smallest outcome:** `mietver` and `steuer 202` find `Mietvertrag.txt` and `steuer_2026-final.txt` in Files search, in global search and in the facet counts, and the full name still ranks first.
- **Owner: core**, `stube-search`; no module changes.
- **Measured** (PostgreSQL 16 in Docker on a loaded laptop; 100 000 documents, 30 000 with a 4 KB body; the real statements; median of five; 20 000 visible ids, which is the prefilter path, and no ids, which is the post-filter path):
  - Prefix of three characters, lexical: 9 to 70 ms with ids (a prefix of the commonest word is the 70), 37 to 419 ms without (the 419 is the commonest word, whole word 700 ms).
  - Prefix of two characters, lexical: 61 to 73 ms with ids, 355 to 504 ms without. That is why the minimum is three; one constant (`MIN_CHARS` in `prefix.rs`) changes it.
  - Statement built once, same data: lexical prefix of the commonest word, three characters, 1 333 ms before and 70 ms after; facet counts, whole commonest word, 474 ms before and 35 ms after (prefix: 1 103 and 51 ms).
- **Not measured:** the snippet query (it runs on at most one page); an instance with more than 100 000 documents.

## Non-goals

- Matching inside German compounds (`vertrag` in `Mietvertrag`) and any substring match. They need a trigram index (about 10 to 15 MB per 100 000 titles, not built).
- A prefix on a word before the last one, accent folding, and fuzzy matching.
- A query-while-typing change in the clients: the web launcher already waits 200 ms and drops late answers; the Photos app searches on Enter only. Neither is touched here.
