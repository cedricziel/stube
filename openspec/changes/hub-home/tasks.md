# Tasks

Hub only, commit scope `app-files`. One group, one PR, in this order. All test data is synthetic. Widget tests run at 320 and 834 dp, at text scale 2x, in light and dark.

## 1. Home greets and leads to the apps

- [x] 1.1 Home is the first and start tab with the household, its switcher, the bell, the account, the greeting, the date and the app tiles with Search; prove with `home_test.dart::hub_opens_on_home`, `a_tile_opens_its_app_and_an_app_that_is_off_has_none`, `a_link_still_goes_to_its_target`, `home_fits_small_wide_large_and_dark` and `home_tiles_are_named_and_large_enough`.
- [x] 1.2 Update the "General app: Home" row in `docs/design/README.md` and check 9.1's Home half.

## 2. Recently changed files

- [x] 2.1 "Pick up where you left off" lists the documents changed last and opens one; prove with `recent_files_open_their_file`, `an_unreadable_list_hides_the_part`, `a_household_switch_drops_late_files` and `the_greeting_is_right_after_hours_away`.

## 3. New photos

- [x] 3.1 The card shows the newest album with unseen photos and opens it; prove with `the_newest_album_with_new_photos_is_shown`, `no_new_photos_no_card`, `a_household_switch_drops_late_photos`, `new_photos_past_the_first_page_are_found`, `a_name_is_given_only_when_all_new_photos_were_read`, `new_photos_fill_the_card` and `a_late_count_does_not_bring_photos_back_once_turned_off`.
- [x] 3.2 Run the `verify` skill, and every applicable required CI check passes.

## 4. Today

- [x] 4.1 The day's appointments, the due tasks and the device's time zone can be read; prove with `today_test.dart` in `stube_core`, `device_zone_test.dart::a_changed_zone_is_read_again` and `a_device_that_does_not_say_has_no_zone`.
- [x] 4.2 Home shows them below the tiles, with the line under the date, and its parts do not move; prove with `home_parts_test.dart` and `home_today_test.dart`, such as `today_lists_what_is_left_and_due`, `an_older_server_shows_the_appointments_alone`, `a_changed_zone_is_used`, `without_a_zone_only_the_appointments_are_missing`, `nothing_moves_when_today_fills_in`, `a_pull_reads_today_again` and `a_household_switch_drops_today`.
