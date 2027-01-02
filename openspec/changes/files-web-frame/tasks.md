# Tasks

## 1. Toolbar, rows, footer and phone (scope `files`)

- [x] 1.1 The wide toolbar, the rows and the footer; prove with `frame.test.ts` (`names_what_adds_things_and_says_which_view_is_on`, `shows_name_modified_and_size_and_still_tells_the_kind`, `says_how_many_items_are_shown_and_selected`).
- [x] 1.2 The phone layout at 390 and 320 px, light and dark; prove with `frame.test.ts` (`offers_one_add_button_and_more_on_a_phone`, `sorts_from_more_on_a_phone_and_reverses_the_current_one`) and `browser/files-frame.browser.test.ts` (`fits_%i_px_with_the_date_and_size_under_the_name_in_the_%s_theme`).
- [x] 1.3 The widths between, with Details closed and open; prove with `browser/files-widths.test.ts` (`fits_%i_px_with_details_closed_and_open`, `still_names_new_folder_and_upload_in_the_default_window`).

## 2. Folder item counts (scope `files`)

- [x] 2.1 `child_count` in the folder listing; prove with `tests/folders.rs` (`a_folder_says_how_much_is_in_it_without_the_trash`, `a_count_stops_at_a_thousand_and_then_leaves_hidden_names_uncounted`, `an_empty_mounted_folder_gives_no_number`, `someone_who_may_see_only_a_subfolder_learns_nothing_about_its_parent`) and `tests/sharing.rs` (`a_link_counts_only_what_is_below_its_folder`).
- [x] 2.2 The number in the rows; prove with `web/test/folder-counts.test.ts`.

## 3. Shares of a page of items (scope `core`)

- [x] 3.1 `GET /shares?objects=`; prove with the `many_objects_*` tests in `stube-authz`.
- [x] 3.2 `GET /share-links?objects=`; prove with the `many_objects_*` tests in `links.rs`.

## 4. Who can see what (scope `files`)

Requires: files-web-frame group 1, files-web-frame group 3

- [x] 4.1 The Shared column, the line below the list and their refresh after changes in Details; prove with `shared-column.test.ts` and `tests/browser/rows-stay.test.ts`.

## 5. Who a shared space is for (scope `files`)

Requires: files-web-frame group 4

- [x] 5.1 `audience` in the space listing and the line worded by it; no row requests without a column; prove with `tests/spaces.rs` and `shared-column.test.ts`.
