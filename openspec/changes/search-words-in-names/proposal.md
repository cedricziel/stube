# Proposal

## Why

A person who saves `Mietvertrag.txt` expects `Mietvertrag` to find it, and today it does not. PostgreSQL's default text parser reads `Mietvertrag.txt` as one file token, so the index holds `mietvertrag.txt` and nothing else. The same happens with `Stromrechnung.pdf.txt` (`Stromrechnung`), `steuer_2026-final.txt` (`steuer`, `2026`, `final`), `Grüße & Notiz.txt` (`Notiz`) and `renamed.bin` (`renamed`). Only the exact full name works. This is the most common way people look for a file.

## What Changes

- The core turns ASCII punctuation (everything except the apostrophe) into word separators in the text of every document and in every query, with one SQL definition (`core.search_fold`, `core.search_fold_query`, `core.search_tsv`) that both sides call, so they cannot drift apart.
- Quoted text splits like the index (`"steuer_2026"` is the phrase `steuer 2026`). A `-word` exclusion keeps its meaning, and a negated term that holds separators becomes a negated phrase (`-pdf.txt` excludes `pdf.txt`, it does not require `txt`).
- A document titled exactly like the query ranks first, ahead of longer names that share its words.
- Documents indexed before this change are rewritten in the background by the recurring job `core.search-refold` (every five minutes, per household, 500 rows per transaction, from the stored title and body, no module and no blob involved). Until a row is rewritten it is matched the old way, so nothing becomes unfindable while the job runs.
- A household whose job rewrote old documents also gets one reindex; a household with none gets no automatic run. A text file whose NUL characters kept it out of the index (`search-storable-text`) was never stored, so only paging the sources brings it back.
- Migration `0003_search_fold`: three functions, a `fold` column (1 old, 2 folded) and a partial index over the rows still to rewrite. Schema only; rollback is in the file.

## Capabilities

### Modified Capabilities

- `search`: three ADDED requirements on `search-and-activity` (the base spec is not archived yet, so a MODIFIED delta could not apply).

## Impact

- **Who benefits:** everyone who looks for a file, note or track by a word of its name.
- **Smallest outcome:** the five names above are found by their words in Files search and global search, the full name still works and ranks first, and an instance with old documents repairs itself.
- **Owner: core**, `stube-search`; every module that submits documents benefits without a change.
- **Measured** (PostgreSQL 16 in Docker on a loaded laptop; 100 000 documents, 30 000 of them with a 4 KB body): the rewrite took 115 s in 200 batches; the table grew from 424 to 447 MB (+5 %) and the full-text index from 48 to 54 MB (+12 %) once vacuumed (up to 683 MB and 104 MB with dead rows until autovacuum runs); an idle poll takes 0.03 ms; lexical query times did not get worse (median of seven runs, old statement on old rows, new statement on old rows, new statement on rewritten rows: 302, 251 and 257 ms for the commonest word, 50, 49 and 47 ms for a word in 6 700 rows, 4.1, 4.8 and 3.8 ms for a rare word; half old, half rewritten rows measured the same).
- **Not measured:** the reindex that follows. Its cost is that of any reindex (Files reads each text file once); the instance stays searchable during it.

## Non-goals

- Prefix matching (`mietver`), matching inside German compounds (`rechnung` in `Stromrechnung`), camelCase and digit boundaries, and accent folding. They need a different index (see the report on prefix search).
- Highlighting inside dotted words in snippets: `ts_headline` reads the raw body, so a match in `a.b` is not marked.
- Removing the old-way branch and the refold job. They can go one release after every instance has run the job.
