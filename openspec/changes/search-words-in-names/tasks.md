# Tasks

Stacked on `search-storable-text`. One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. Words in names

- [x] 1.1 Fold separators in the index and the query (migration `0003_search_fold`, `core.search_fold`, `core.search_fold_query`, `core.search_tsv`; the drain, the lexical statement, the facet statement and the snippet query use them); prove with `http::tests::words_of_a_file_name_are_found_across_separators` (Files search and global search, red on `main`) and `query::tests::words_of_a_name_are_found_across_separators`, `quotes_and_exclusion_split_names_like_the_index`.
- [x] 1.2 Rank a document titled like the query first; prove with `query::tests::the_full_name_ranks_before_longer_names` and the ranking assertions of the end-to-end test of 1.1.
- [x] 1.3 Match a row not yet rewritten the old way; prove with `query::tests::rows_not_yet_refolded_are_found_as_they_were_indexed`.

## 2. Existing documents

- [x] 2.1 The recurring `core.search-refold` job rewrites `fold < 2` rows in batches; prove with `refold::tests::old_documents_are_rewritten_in_batches_and_their_words_are_found`, `a_run_with_nothing_to_rewrite_is_done`, `a_body_too_big_for_a_vector_is_truncated_and_does_not_block_the_run`.
- [x] 2.2 The job starts one reindex for a household whose old documents it rewrote, so objects that never reached the index come back; prove with `refold::tests::every_household_is_reindexed_once_after_its_documents_are_rewritten`, `a_run_someone_started_is_not_doubled_and_the_household_still_gets_its_own` and `http::tests::files_that_never_got_indexed_come_back_without_a_manual_reindex`.
- [x] 2.3 A household with no document to rewrite gets no automatic reindex (a new household's first job run raced with a manager's reindex); prove with `refold::tests::a_new_household_gets_no_automatic_reindex`, `a_household_with_only_current_documents_gets_no_automatic_reindex`, `many_old_documents_start_one_reindex` and `http::tests::a_household_with_nothing_old_gets_no_automatic_reindex`.

## 3. Later

- [ ] 3.1 One release after this change: remove the `fold < 2` branches, the job and its schedule, and the unfolded index (a separate change).
