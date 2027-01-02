# Tasks

## 1. Home greets and leads to the apps (scope `ui`)

- [x] 1.1 Greeting, household and tiles where the empty desktop was, Home on the phone's bar, back goes to Home, and the two `client-architecture` amendments; prove with `web/shell/test/browser/home.test.ts` (`a_fresh_desktop_is_home`, `home_sets_the_window_aside`, `back_past_the_first_app_is_home`, `six_controls_fit_one_row_at_360`, `the_tiles_keep_to_the_start_with_one_gap`, `all_windows_minimised_is_home_and_the_last_close_focuses_its_heading`, `a_window_set_aside_returns_at_desktop_width`, `a_long_household_name_stays_on_a_narrow_screen`, `a_german_app_name_keeps_to_one_line_at_%ipx`).

## 2. Recently changed files (scope `ui`)

- [x] 2.1 "Pick up where you left off"; prove with `home.test.ts` (`recent_files_open_their_file`, `an_unreadable_list_hides_the_part`, `a_household_switch_drops_late_files`, `nothing_is_read_without_the_files_app`, `the_list_is_read_again_when_the_page_comes_back`, `a_long_file_name_stays_on_a_narrow_screen`, `the_part_starts_at_the_greetings_edge_and_does_not_move_the_tiles`).

## 3. New photos (scope `ui`)

- [x] 3.1 The card of the newest album with unseen photos; prove with `home.test.ts` (`the_newest_album_with_new_photos_is_shown`, `a_picture_that_does_not_load_is_left_out`, `no_new_photos_no_card`, `a_name_is_given_only_when_all_new_photos_were_read`, `a_household_switch_drops_late_photos`, `files_wait_for_photos_that_come_within_a_second`, `photos_after_a_second_go_after_the_files`, `a_new_album_on_return_goes_after_the_files`, `the_pictures_open_the_album_and_add_no_stop`, `nothing_is_read_without_the_photos_app`, `the_cards_fit_at_%ipx`).
- [x] 3.3 Home reads without asking for access; prove with `home_never_asks_for_access` in `home.test.ts`.
- [ ] 3.2 Run the `verify` skill, and every applicable required CI check passes.

## 4. Today (scope `ui`)

- [x] 4.1 What today still holds, as a line beside the date and a list below the apps; prove with the tests under `Home: today` in `home.test.ts`, such as `today_shows_what_is_left_and_what_is_due`, `one_half_that_fails_or_has_holes_leaves_the_other`, `the_line_leads_to_the_list` and `today_comes_before_the_files_and_asks_once_for_the_tasks_of_all_lists`.
