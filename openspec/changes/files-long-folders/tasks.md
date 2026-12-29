# Tasks

One PR per group, commit scope `files`. Each task names the test that proves it. The window does not need the server routes, so it lands first.

## 1. The first page at once

- [x] 1.1 The shared list asks for more and shows loading and failure; prove with `list-view.test.ts` `asks_for_more_near_the_end_and_not_before`, `a_page_that_failed_offers_to_try_again_and_keeps_the_place`, `select_all_of_an_incomplete_list_is_left_to_its_owner`, `the_owner_can_move_the_list_to_its_top`.
- [x] 1.2 Folders load page by page, the server sorts, a refresh reads the loaded pages and select all loads the rest; prove with `long-folder.test.ts` and `listing.test.ts`.
- [x] 1.3 A view link's window loads the same way; prove with `link-mode.test.ts`.
- [x] 1.4 Going back returns to the place; prove with `list-scroll.test.ts` in the browser. Task 2.5 replaced the first way.
- [x] 1.5 A long selection goes to the trash four at a time and once; prove with `a_long_selection_goes_to_the_trash_a_few_at_a_time_and_once` and `moves.test.ts` `a_long_selection_waits_when_the_server_asks_for_fewer_requests`.

## 2. Rows change in place

- [x] 2.1 The `name` filter on the listing and on `files_list`; prove with `folders.rs` `a_name_finds_the_one_child_that_has_it`.
- [x] 2.2 The placed route; prove with `a_changed_child_says_what_comes_before_it`, `the_place_after_a_child_the_caller_may_not_view_is_not_told` and `a_placed_request_takes_at_most_a_hundred_ids`.
- [x] 2.3 Measure long folders and decide on indexes; run `long_folder_timings`.
- [x] 2.4 Changes from `/changes` update single rows, and more than a refresh would cost read the loaded pages again; prove with `listing.test.ts`, `live.test.ts` and `long-folder.test.ts` `an_upload_deep_in_the_list_costs_two_requests_and_keeps_the_place`.
- [x] 2.5 Going back returns to the place at any depth and shows the known rows at once; prove with `going_back_shows_the_rows_of_before_at_the_old_place`, `kept_rows_wait_until_the_server_confirms_access` and `what_changed_while_away_shows_on_the_way_back`.

## 3. Checks that need every row

- [x] 3.1 Name checks, folder pickers, search hits and note links are right for rows that are not loaded.
- [x] 3.2 Prove the whole with 20,000 files in a browser: requests, time to the first row, scrolling to the end, select all, one upload.

## 4. Follow-up

- [x] 4.1 The server sorts names by the numbers in them, so long and short folders agree; prove with `folders.rs` `names_are_listed_as_people_count_across_pages`.

## 5. The trash

- [x] 5.1 The trash loads page by page; prove with `places.test.ts` `shows_its_first_page_and_reads_the_next_near_the_end`, `a_page_that_failed_keeps_the_rows_and_offers_to_try_again`, `a_page_of_hidden_rows_does_not_end_the_list` and `leaving_it_drops_a_page_that_is_on_its_way`.
