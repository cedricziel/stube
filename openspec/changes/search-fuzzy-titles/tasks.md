# Tasks

One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. Near titles

- [x] 1.1 Migration `0006_search_fuzzy_titles` (`core.search_trigram_text`, `core.search_ensure_trigram()`, trigram index on titles); prove with `query::tests::near_titles_find_the_title` (table: `Mietvertag`, `vertrag`, `Rechnug`, `Kuendigung` against their titles) and `query::tests::titles_that_differ_are_not_near`.
- [x] 1.2 Titles that contain the query are appended after word hits, only below five; similar titles only without a word hit; only for four letters and no exact-intent syntax; prove with `http::tests::near_titles_come_after_word_hits`, `http::tests::enough_word_hits_add_nothing`, `query::tests::a_misspelling_is_kept_apart_from_a_title_that_contains_the_query`, `query::tests::exact_intent_gets_no_near_titles` and `query::tests::a_title_the_word_hits_already_hold_is_not_added_again`.
- [x] 1.3 Same authorization and filters; facets cover the documents shown; prove with `http::tests::a_near_title_the_caller_may_not_see_is_not_found`, `query::tests::near_titles_honour_the_visible_set_and_the_filters` the facet assertion of `http::tests::near_titles_come_after_word_hits`, and `index::tests::hits_the_caller_may_not_view_do_not_decide_near_titles` (post-filter and pre-filter path: hidden word hits neither add nor hold back a near title).

## 2. Without pg_trgm

- [x] 2.1 `core.search_ensure_trigram()` returns false and does not fail for a role that may not create the extension; prove with `query::tests::ensure_trigram_returns_false_without_privilege`.
- [x] 2.2 With the extension absent, search answers from words alone and reports no error; prove with `query::tests::search_works_without_trigram_support`.
