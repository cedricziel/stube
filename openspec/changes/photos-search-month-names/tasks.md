# Tasks

One group, one PR, commit scope `photos`. Each task names the failing test that proves it, written first.

## 1. Months in two languages

- [x] 1.1 The document names the capture month in German and English; prove with `search::tests::every_month_is_named_in_german_and_english`, `search::tests::capture_month_comes_from_taken_local` and `search::tests::no_month_words_without_taken_local`.
- [x] 1.2 End to end through the real server and the core search; prove with `photos_search::member_finds_own_photo_by_each_indexed_field` (the word `Juli`) `photos_search::a_march_photo_is_found_in_either_language` and, for the denied variant, `photos_search::private_photo_of_another_member_is_not_found`.
