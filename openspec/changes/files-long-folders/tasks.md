# Tasks

One PR per group, commit scope `files`. Each task names the test that proves it. The window does not need the server routes, so it lands first.

## 1. The first page at once

- [x] 1.1 The shared list asks for more and shows loading and failure; prove with `list-view.test.ts` `asks_for_more_near_the_end_and_not_before`, `a_page_that_failed_offers_to_try_again_and_keeps_the_place`, `select_all_of_an_incomplete_list_is_left_to_its_owner`, `the_owner_can_move_the_list_to_its_top`.
- [x] 1.2 Folders load page by page, the server sorts, a refresh reads the loaded pages and select all loads the rest; prove with `long-folder.test.ts` and `listing.test.ts`.
- [x] 1.3 A view link's window loads the same way; prove with `link-mode.test.ts`.
- [x] 1.4 Going back loads up to five pages again and returns to the place; prove with `going_back_loads_the_pages_of_before_and_returns_to_the_place`.
- [x] 1.5 A long selection goes to the trash four at a time and once; prove with `a_long_selection_goes_to_the_trash_a_few_at_a_time_and_once` and `moves.test.ts` `a_long_selection_waits_when_the_server_asks_for_fewer_requests`.

## 2. Rows change in place

- [ ] 2.1 The `name` filter on the listing and on `files_list`; prove with `folders.rs` `a_name_finds_the_one_child_that_has_it`.
- [ ] 2.2 The placed route; prove with `a_changed_child_says_what_comes_after_it` and `a_placed_request_takes_at_most_a_hundred_ids`.
- [ ] 2.3 Measure long folders and decide on indexes; run `long_folder_timings`.
- [ ] 2.4 Changes from `/changes` update single rows; more than 100 changes read the loaded pages again.
- [ ] 2.5 Going back returns to the place at any depth and shows the known rows at once.

## 3. Checks that need every row

- [ ] 3.1 Name checks, folder pickers, search hits and note links are right for rows that are not loaded.
- [ ] 3.2 Prove the whole with 20,000 files in a browser: requests, time to the first row, scrolling to the end, select all, one upload.

## 4. Follow-up

- [ ] 4.1 The server sorts names by the numbers in them, so long and short folders agree. Try an ICU collation with numeric order and an index first.
