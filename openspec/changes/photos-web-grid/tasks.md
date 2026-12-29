## 1. Rows and marks (scope `photos`)

- [x] 1.1 Rows by day; prove with `server/crates/stube-photos/web/tests/rows.test.ts`.
- [x] 1.2 The place is kept; prove with `tests/browser/rows.browser.test.ts`.
- [x] 1.3 Marks on an item; prove with `tests/photo-tile.test.ts` (`marks_a_video_and_a_favourite`).
- [x] 1.4 Scroll a library of 5,000 photos and report the timings.
- [x] 1.5 A part that cannot be loaded is said; prove with `tests/lazy.test.ts`.
- [ ] 1.6 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

## 2. The menu and the month strip (scope `photos`)

- [x] 2.1 Menu at a point; prove with `web/packages/ui/test/browser/menu-at.test.ts`.
- [x] 2.2 The menu of an item; prove with `tests/browser/item-menu.browser.test.ts`.
- [x] 2.3 A month strip over the photos; prove with `tests/browser/phone.browser.test.ts` (`the_photos_use_the_whole_width_with_the_same_margin_on_both_sides`, `the_strip_is_out_of_sight_and_takes_no_taps_at_rest`, `scrolling_shows_it_with_the_month_beside_the_thumb_and_it_goes_again`, `only_the_thumb_takes_touches_and_the_rest_of_the_strip_reaches_the_photos`, `dragging_the_thumb_changes_the_month`, `focus_keeps_it_in_sight`, `it_does_not_fade_where_motion_is_reduced`, `scrolling_shows_no_strip_where_everything_fits_on_about_one_screen`).
- [ ] 2.4 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

## 3. The selection bar (scope `photos`)

- [x] 3.1 One bar while selecting; prove with `tests/browser/selection-bar.browser.test.ts`.
- [ ] 3.2 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

## 4. Previews still being made (scope `photos`)

- [x] 4.1 Say `state` in the missing-thumbnail problem; prove with `pending_is_derivative_unavailable_problem`.
- [x] 4.2 Wait for a pending preview; prove with `tests/preview-pending.test.ts`.
- [ ] 4.3 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

## 5. The top of an album (scope `photos`)

- [x] 5.1 Cover, title, contents and audience; prove with `tests/album-header.test.ts`.
- [ ] 5.2 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

## 6. The grid of an album (scope `photos`)

- [x] 6.1 Rows and marks as on the timeline; prove with `tests/album-grid.test.ts`.
- [ ] 6.2 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

## 7. The totals of an album (scope `photos`)

- [x] 7.1 Totals on the first page of the list and the tool; prove with `contents_say_what_the_whole_list_shows_each_person`.
- [x] 7.2 The header says them from the first page; prove with `tests/album-header.test.ts`.
- [ ] 7.3 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.
