# Tasks

## 1. Frame (scope `photos`)

- [x] 1.1 Sidebar with views and albums; prove with `server/crates/stube-photos/web/tests/frame.test.ts` (`opens_an_album_from_the_sidebar`, `marks_what_is_new_in_shared_albums`, `a_guest_sees_views_and_no_albums`, `creates_an_album_from_the_sidebar`, `shows_at_most_twelve_of_each_with_new_shared_ones_first`, `does_not_read_the_albums_for_each_photo_step`).
- [x] 1.2 Phone backup line; prove with `frame.test.ts` (`says_up_to_date_only_when_every_phone_is`) and `tests/browser/frame.browser.test.ts` (`phone_backups_sit_below_the_albums_on_a_phone`, `phone_backups_sit_above_them_on_a_phone`).
- [x] 1.3 One-line toolbar and narrow layout; prove with `tests/browser/frame.browser.test.ts` (`the_first_photo_is_high_on_a_phone`, `the_grid_uses_the_width_of_a_phone`, `the_sidebar_leaves_with_the_width`).
- [x] 1.5 Whole filters and a title that names the view on a phone; prove with `tests/browser/frame.browser.test.ts` (`no_filter_is_cut_off_on_a_phone`, `the_phone_title_names_the_view_and_not_the_app_again`).
- [ ] 1.4 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.
