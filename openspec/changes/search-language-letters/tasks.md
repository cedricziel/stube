# Tasks

One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. Letters and word forms

- [x] 1.1 One letter fold on both sides, after stemming (migration `0005_search_letters`, `core.search_letters`, `core.search_tsv3`, `core.search_match_query3`); prove with `query::tests::spellings_of_a_word_find_each_other` (table of real pairs, default and German households) and `spellings_that_differ_do_not_match`.
- [x] 1.2 Singular and plural, German and English, with no household language; prove with the same table (`Steuer`/`Steuern`, `Frau`/`Frauen`, `house`/`houses`) and `query::tests::an_explicit_language_keeps_its_stemmer`.
- [x] 1.3 The start of a word as typed finds what the whole word finds; prove with `query::tests::typing_a_word_never_loses_its_hit`.
- [x] 1.4 Stop words only still find a title equal to them; prove with `query::tests::a_query_of_stop_words_finds_the_title_that_is_exactly_that`.
- [x] 1.5 Facet counts agree with results; prove with `query::tests::facet_counts_and_results_agree_for_a_spelling`.

## 2. Existing documents

- [x] 2.1 The refold job rewrites `fold < 3` rows and starts the reindex only for rows of `fold = 1`; a row of `fold = 2` is matched as before until rewritten; prove with `refold::tests::documents_of_fold_two_are_rewritten_without_a_reindex` and `query::tests::rows_indexed_before_the_letter_fold_are_found_as_they_were`.
- [x] 2.2 End to end through the real server; prove with `http::tests::a_german_family_finds_names_by_any_spelling`.
- [x] 2.3 The admin page names `simple` "Automatic (German, English)"; prove with `web/system` `search.test.ts`.
