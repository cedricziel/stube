# Tasks

## 1. Frame (scope `photos`)

- [x] 1.1 Sidebar with views and albums; prove with `server/crates/stube-photos/web/tests/frame.test.ts` (`opens_an_album_from_the_sidebar`, `marks_what_is_new_in_shared_albums`, `a_guest_sees_views_and_no_albums`, `creates_an_album_from_the_sidebar`, `shows_at_most_twelve_of_each_with_new_shared_ones_first`, `does_not_read_the_albums_for_each_photo_step`).
- [x] 1.2 Phone backup line; prove with `frame.test.ts` (`says_up_to_date_only_when_every_phone_is`) and `tests/browser/frame.browser.test.ts` (`phone_backups_sit_below_the_albums_on_a_phone`, `phone_backups_sit_above_them_on_a_phone`).
- [x] 1.3 One-line toolbar and narrow layout; prove with `tests/browser/frame.browser.test.ts` (`the_first_photo_is_high_on_a_phone`, `the_grid_uses_the_width_of_a_phone`, `the_sidebar_leaves_with_the_width`).
- [x] 1.5 Whole filters and a title that names the view on a phone; prove with `tests/browser/frame.browser.test.ts` (`no_filter_is_cut_off_on_a_phone`, `the_phone_title_names_the_view_and_not_the_app_again`).
- [x] 1.6 The two tabs in the title's place on a phone; prove with `tests/browser/albums-phone.browser.test.ts` (`the_tabs_take_the_titles_place_at_390px`, `the_first_tab_keeps_its_name_in_favourites`, `the_tabs_and_buttons_are_whole_at_320px_on_the_timeline`, `the_tabs_and_buttons_are_whole_at_320px_on_albums`, `an_opened_album_has_no_tabs`, `the_focus_stays_on_the_tab_that_was_chosen`, `a_count_of_new_albums_keeps_one_title_line_at_390px_on_the_timeline`, `a_count_of_new_albums_keeps_one_title_line_at_390px_on_albums`).
- [x] 1.7 One title line at 360 px; prove with `tests/browser/albums-phone.browser.test.ts` (`the_title_line_is_one_row_and_upload_an_icon_at_360px`, `the_albums_title_line_is_one_row_at_360px`, `upload_keeps_its_word_from_390px`).
- [ ] 1.4 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

## 2. Filters behind one button (scope `photos`)

- [x] 2.1 Two lines of buttons on a phone, with the filters in a menu; prove with `server/crates/stube-photos/web/tests/browser/narrow-bar.browser.test.ts` (`stands in two rows of buttons above the first picture`, `keeps the filters behind one button and the photos where they are`, `is walked in reading order`).
- [x] 2.2 The menu says which filter is on; prove with `web/packages/ui/test/browser/menu.test.ts` (`says_which_one_is_chosen`, `is_walked_and_chosen_by_keyboard`).
- [x] 2.3 Two lines of bar on a tablet; prove with `server/crates/stube-photos/web/tests/browser/tablet-bar.browser.test.ts` (`takes_two_lines_at_721_px` to `takes_two_lines_at_900_px`).
