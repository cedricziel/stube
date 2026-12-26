# Tasks

One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. Documents with NUL characters

- [x] 1.1 Drop NUL from title, body and facet values in `StoredDocument::from`; prove with `document::tests::a_nul_character_never_reaches_a_stored_field` and, at the level people notice, `http::tests::text_file_with_a_nul_character_is_found_by_name_and_content` (Files search and global search).
- [x] 1.2 A document with NUL no longer fails a reindex run; prove with `reindex::tests::a_document_with_a_nul_character_does_not_stop_a_reindex`.
- [x] 1.3 Drop NUL from the query text and facet filter values in `execute_query`; prove with the `?query=brief%00` request in the end-to-end test of 1.1.
