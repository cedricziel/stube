# Tasks

Two groups, one PR each, commit scope `files`. Each task names the failing test that proves it, written first.

## 1. The search (no UI)

- [x] 1.1 The route holds the query and the scope; prove with `file-search.test.ts` `the_query_and_the_scope_live_in_the_path`, `any_text_survives_the_round_trip`, `only_the_search_path_is_a_search`, `a_scope_that_is_not_a_folder_id_is_dropped`.
- [x] 1.2 Typing delay, minimum length, one request, late answers dropped, requests aborted; prove with `sends_nothing_below_two_characters_and_says_so`, `waits_200ms_after_the_last_keystroke_and_sends_one_request`, `drops_an_answer_that_arrives_after_a_newer_query`, `aborts_the_request_of_a_query_that_is_replaced`, `the_same_query_again_sends_nothing`, `stops_everything_when_the_window_closes`.
- [x] 1.3 Scope, results, text shown as text, empty and failed states, paging, no logging; prove with `limits_the_search_to_a_folder_only_when_asked`, `shows_the_text_found_only_where_the_name_does_not_contain_the_words`, `an_empty_answer_is_a_result_and_two_letters_get_a_hint`, `a_failed_search_is_a_problem_and_a_retry_runs_it_again`, `more_appends_the_next_page_by_its_cursor`, `a_failed_next_page_keeps_the_rows_and_can_be_retried`, `writes_nothing_to_the_console`.
- [x] 1.4 Locations: rows at once, four lookups at a time, once per object, a failure never hides a row, only visible names; prove with `rows_appear_at_once_and_the_location_fills_in`, `a_failed_location_never_hides_the_row`, `asks_for_four_locations_at_a_time`, `asks_for_a_location_once_per_object`, `names_the_space_and_the_folders_below_it`, `starts_at_shared_with_me_when_the_upper_folders_are_not_visible`.

## 2. The window

- [ ] 2.1 The search field, the scope switch and the result list from shared components; Enter opens, a second action opens the folder; hint, empty, loading and error states; prove with component tests (written first).
- [ ] 2.2 `/` focuses the field outside text inputs; Escape clears; back from an opened file returns to the search; a hit that is gone gives the "no longer there" message; prove with keyboard and route tests.
- [ ] 2.3 Phone layout and axe checks; Day and Evening screenshots on synthetic data in the PR.
