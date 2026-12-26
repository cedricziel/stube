# Tasks

One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. Near titles

- [x] 1.1 Migration `0007_search_fuzzy_titles` (`core.search_trigram_text`, `core.search_ensure_trigram()`, trigram index on titles); prove with `query::tests::near_titles_find_the_title` (table: `Mietvertag`, `vertrag`, `Rechnug`, `Kuendigung` against their titles) and `query::tests::titles_that_differ_are_not_near`.
- [x] 1.2 Titles that contain the query are appended after word hits, only below five; similar titles only when no viewable word hit and no viewable containing title exists; only for four letters and no exact-intent syntax, `OR` included; a near title never ranks above a word hit, also in hybrid mode; prove with `http::tests::near_titles_come_after_word_hits`, `http::tests::enough_word_hits_add_nothing`, `query::tests::a_misspelling_is_kept_apart_from_a_title_that_contains_the_query`, `http::tests::a_similar_title_is_left_out_when_a_title_contains_the_query`, `query::tests::exact_intent_gets_no_near_titles`, `query::tests::an_or_between_words_is_query_syntax_and_gets_no_near_titles`, `query::tests::a_year_does_not_lift_a_short_word_over_the_misspelling_limit`, `http::tests::a_year_does_not_make_a_short_word_a_misspelling`, `misspelling::tests::every_query_word_must_be_in_the_title_and_one_of_them_slipped`, `misspelling::tests::edits_count_a_change_an_insertion_a_deletion_and_a_swap_as_one`, `index::tests::taking_a_near_title_out_leaves_the_order_of_the_word_hits`, `index::tests::a_near_title_ranks_after_every_word_hit_even_when_it_is_also_a_semantic_hit` and `query::tests::a_title_the_word_hits_already_hold_is_not_added_again`.
- [x] 1.3 Same authorization and filters; facets cover the documents shown; prove with `http::tests::a_near_title_the_caller_may_not_see_is_not_found`, `query::tests::near_titles_honour_the_visible_set_and_the_filters` the facet assertion of `http::tests::near_titles_come_after_word_hits`, and `index::tests::hits_the_caller_may_not_view_do_not_decide_near_titles` (post-filter and pre-filter path: hidden word hits neither add nor hold back a near title) and `index::tests::hidden_titles_do_not_use_up_the_near_titles_the_caller_may_view` (the cap of fifty counts viewable titles only).

## 2. Without pg_trgm

- [x] 2.1 `core.search_ensure_trigram()` returns false and does not fail for a role that may not create the extension; prove with `query::tests::ensure_trigram_returns_false_without_privilege`.
- [x] 2.2 With the extension absent, search answers from words alone and reports no error; prove with `query::tests::search_works_without_trigram_support`.

## 3. Backup and restore

- [x] 3.1 The restore leaves the trigram index out of the table of contents and an older dump is unchanged; prove with `pg::tests::the_trigram_index_is_left_out_of_a_restore_and_nothing_else` and `pg::tests::a_list_from_before_the_trigram_index_is_unchanged`.
- [x] 3.2 Every start builds the extension and index where the role may; prove with `query::tests::the_trigram_index_comes_back_at_start`.
- [x] 3.3 The deploy recovery drill proves the restore without the index or extension, the start that builds both, a start where creating the extension is refused, and the next start after it is allowed again; `deploy/tests/recovery.sh`. The same drill makes a backup of a database with no trigram index or extension, as before this change, and `backup verify --deep` passes for it; `deploy/tests/household.py` proves after the restore that the owner finds `Mietvertag` and the other member does not.
