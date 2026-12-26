# Tasks

Stacked on `search-words-in-names`. One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. Prefix on the last word

- [x] 1.1 Split a query at its last word and decide where nobody is typing one (`prefix.rs`); prove with `prefix::tests::the_last_word_is_a_prefix_from_three_characters` and `no_prefix_where_the_person_is_not_typing_a_word`.
- [x] 1.2 Match the prefix in the lexical statement; rank whole words before prefix-only matches and keep the full name first (migration `0004_search_prefix`, `core.search_match_query`); prove with `query::tests::the_beginning_of_the_last_word_finds_a_name`, `whole_words_rank_before_prefix_matches_and_the_full_name_first` and `no_prefix_for_a_finished_quoted_or_excluded_word`.
- [x] 1.3 Whatever is typed is a query, never an error; prove with `query::tests::any_input_is_a_query_and_never_an_error`.
- [x] 1.4 Facet counts, snippets and results use the same match; prove with `query::tests::facet_counts_and_results_agree_for_a_prefix`.
- [x] 1.5 End to end in Files search (in a folder), global search and facet counts; prove with `http::tests::the_beginning_of_the_last_word_finds_a_file` (red with `MIN_CHARS` above any word, green with 3).

## 2. Cost

- [x] 2.1 Build the queries once per statement (`OFFSET 0`) and rank only whole-word matches. No test can fail on speed; the evidence is the measurement in the proposal (statement text and data set in the PR).
- [x] 2.2 Neither statement is cached by name: Postgres plans a named statement generically after five runs, and the generic plan is up to a hundred times slower here; prove with `query::tests::the_match_statements_are_never_cached_by_name` (red: two named statements).
