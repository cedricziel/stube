# Tasks

## 1. Home greets and leads to the apps (scope `ui`)

- [ ] 1.1 Greeting, household and tiles where the empty desktop was, Home on the phone's bar, back goes to Home, and the two `client-architecture` amendments; prove with `web/shell/test/browser/home.test.ts` (`a_fresh_desktop_is_home`, `home_sets_the_window_aside`, `back_past_the_first_app_is_home`, `six_controls_fit_one_row_at_360`).

## 2. Recently changed files (scope `ui`)

- [ ] 2.1 "Pick up where you left off"; prove with `home.test.ts` (`recent_files_open_their_file`, `an_unreadable_list_hides_the_part`, `a_household_switch_drops_late_files`).

## 3. New photos (scope `ui`)

- [ ] 3.1 The card of the newest album with unseen photos; prove with `home.test.ts` (`the_newest_album_with_new_photos_is_shown`, `no_new_photos_no_card`, `a_name_is_given_only_when_all_new_photos_were_read`, `a_household_switch_drops_late_photos`).
- [ ] 3.2 Run the `verify` skill, and every applicable required CI check passes.
