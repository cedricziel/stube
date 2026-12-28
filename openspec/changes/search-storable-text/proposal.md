# Proposal

## Why

A person who saves a text file in Files expects to find it by its name. Today a text file that contains a NUL character (U+0000) is never indexed, not even under its name. PostgreSQL cannot store NUL in `text` or `jsonb`, so the submission fails with "unsupported Unicode escape sequence", the `files.index` job retries ten times with `index-failed`, and the file stays out of search for good. Two everyday sources produce such files: macOS `._name.txt` companion files on network drives, and Windows text files saved as UTF-16 and read as UTF-8 (a NUL after every letter). The same failure stops a whole reindex run, because a reindex page that cannot queue one document fails as a whole.

## What Changes

- The core drops NUL from a document's title, body and facet values before it queues the document, in `StoredDocument::from`. Every module that submits documents is covered by one change.
- The core drops NUL from the query text and the facet filter values before it builds a cursor or a statement, so a pasted NUL is a query and not a server error.
- No schema, route, tool or OpenAPI change.

## Capabilities

### Modified Capabilities

- `search`: one ADDED requirement on `search-and-activity` (the base spec is not archived yet, so a MODIFIED delta could not apply).

## Impact

- **Who benefits:** anyone whose household holds UTF-16 text files or macOS companion files; they find those files by name again.
- **Smallest outcome:** a text file with NUL characters is found by its name and by the words of its text, over Files search and global search, and one such document no longer fails a reindex run.
- **Owner: core**, `stube-search` only. A UTF-16 file keeps its words once the NULs are gone; the core does not guess encodings.
- **Not covered:** documents that already failed stay unindexed until their object is next saved or a reindex run pages them; the reindex run after this change repairs them.

## Non-goals

- Decoding UTF-16 in Files. Dropping NUL makes ASCII-range UTF-16 text readable; other scripts stay noise until Files decodes by byte-order mark.
- Words across separators in names (`Mietvertrag.txt` found by `Mietvertrag`), which is the next change.
