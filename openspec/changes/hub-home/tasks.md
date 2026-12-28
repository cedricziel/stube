# Tasks

Hub only, commit scope `app-files`. One group, one PR, in this order. All test data is synthetic. Widget tests run at 320 and 834 dp, at text scale 2x, in light and dark.

## 1. Home greets and leads to the apps

- [x] 1.1 Home is the first and start tab with the household, its switcher, the bell, the account, the greeting, the date and the app tiles with Search; prove with `home_test.dart::hub_opens_on_home`, `a_tile_opens_its_app_and_an_app_that_is_off_has_none`, `a_link_still_goes_to_its_target`, `home_fits_small_wide_large_and_dark` and `home_tiles_are_named_and_large_enough`.
- [x] 1.2 Update the "General app: Home" row in `docs/design/README.md` and check 9.1's Home half.

## 2. Recently changed files

- [ ] 2.1 "Pick up where you left off" lists recently changed files and opens one, if an existing read gives them; otherwise the group waits for a server change. Prove with `recent_files_open_their_file`, `an_unreadable_list_hides_the_part` and `a_household_switch_drops_late_files`.

## 3. New photos

- [ ] 3.1 The card shows the newest album with unseen photos and opens it; prove with `the_newest_album_with_new_photos_is_shown`, `no_new_photos_no_card` and `a_household_switch_drops_late_photos`.
- [ ] 3.2 Run the `verify` skill, and every applicable required CI check passes.
