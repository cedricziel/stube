# Tasks

One group is one pull request with at most about 500 changed lines without tests and generated
files, or two where it says so. Each group runs its focused checks and the `verify` skill, and
passes every applicable required CI check. A group that changes the API runs `make api-client`.
A group with a screen has a picture in its pull request and updates the guide.

Groups 1 to 4 need nothing from Calendar. Group 5 waits until Calendar's code for added
calendars is complete. Groups 11 to 13 ship in one release, like groups 8 to 11 of
`several-calendars`.

## 1. A private task list

Two pull requests, about 450 and 350 lines. An assistant or the API can keep a task that nobody
else finds. Unblocks group 2.

- [x] 1.1 Start with `foreign_list_reaches_no_task`, which puts a list that the caller cannot use into the table and tries every route, tool, undo, resolver, search and export. Take every statement of Tasks through the lists that the caller may use. Nobody notices a change.
- [x] 1.2 Start with `private_only_makes_no_shared_collection` in the SDK's tests. Add the option.
- [x] 1.3 Start with `private_list_parity`, `owner_and_admin_find_no_private_task`, `guest_keeps_their_private_list_only`, `existing_lists_and_tasks_are_unchanged`, `private_task_leaves_no_search_document_or_log`, `weekly_task_in_private_is_mine` and `retried_task_in_private_is_added_once`. Add the migration, the private list, `kind` and `tasks` in the list.
- [x] 1.4 Start with `private_list_is_deleted_after_30_days`, `returning_member_finds_their_tasks`, `account_export_holds_my_private_list` and `household_export_says_private_is_left_out`.

## 2. See your private list

Two pull requests, web and Hub, about 250 and 300 lines. A person writes down a present.

- [x] 2.1 Start with "groups lists by who sees them", "says who sees a new task" and "leaves out the person for a weekly task in Private", at 360 pixels and with an axe check. Change the web screens.
- [x] 2.2 Start with the same three tests in `tasks_tab_test.dart`, and `server without kinds shows one group`. Change Hub's native screens.
- [x] 2.3 Start with "says that private lists are deleted" for the dialogs of leaving, removing and deleting an account, in `web/system` and in Hub. Add "private list" to their sentences.

## 3. Move a task

Two pull requests, about 350 and 350 lines. A person who wrote a task into the wrong list corrects it.

- [x] 3.1 Start with `move_task_parity`, `moved_task_has_no_old_id`, `move_into_a_foreign_list_is_not_found`, `retried_move_makes_one_task`, `weekly_task_goes_to_who_moves_it` and `moved_task_leaves_search`. Add both routes and their tools with `always_confirm`, with `mcp_confirm` coverage.
- [x] 3.2 Start with "asks when others gain or lose sight", "asks nothing between household lists" and "retries the same move", on web and in Hub.

## 4. Add many items at once

About 400 lines. A person pastes a shopping list.

- [x] 4.1 Start with `add_items_parity`, `items_are_added_all_or_none`, `retried_items_are_added_once`, `foreign_list_takes_no_items` and `hundred_and_first_item_is_refused`. Add the route and its tool.
- [x] 4.2 Start with "adds each pasted line", "leaves out marks and empty lines", "keeps the field ready after Enter" and "names the line that is too long", on web and in Hub.

## 5. One code for added collections

About 350 lines, most of them moved. Unblocks groups 6 and 7. People who use Calendar notice nothing.

Requires: several-calendars group 3 ("Delete, restore and leave")

- [x] 5.1 Start with `someone_else_never_opens_an_added_collection`, `limit_counts_deleted_ones` and `leaver_loses_what_only_they_saw_after_30_days` in the SDK's tests with a module that has nothing else. Move Calendar's `added.rs` to `stube_sdk::collections::added`, raise the minor contract version and switch Calendar. Calendar's tests pass unchanged. Run `make semver`.
- [x] 5.2 Update the `stube-module` and `stube-core-extension` skills.

## 6. Task lists of one's own

Two pull requests, server and screens, about 350 and 450 lines. A person keeps "Move house" apart.

- [x] 6.1 Start with `create_list_parity`, `list_without_a_kind_stays_shared`, `misleading_list_names_are_refused`, `twenty_first_list_is_refused`, `added_list_is_unknown_to_others`, `restored_list_keeps_its_tasks` and `only_the_owner_deletes_or_restores`. Share Calendar's rule for names, with the module's own words. Add `kind` to creating, deleting with tasks, `restore`, `deleted=true` and exports.
- [x] 6.2 Start with "starts with only you", "says how many tasks go and that they can come back" and "restores a list", on web and in Hub.

## 7. More than two address books, also on the phone

Two pull requests, about 400 and 350 lines: reading any number of books, then adding one. An
assistant can add "Club", and its contacts are on the phone.

- [x] 7.1 Start with `default_books_ignore_added_ones` and `existing_contacts_keep_book_and_etag`. Add the migration and the view, and take `Books` from two places to any number.
- [x] 7.2 Start with `create_book_parity`, `retried_creation_makes_one_book`, `added_book_is_unknown_to_others` over REST, MCP, CardDAV, import, export and `resolve`, `phone_finds_added_books_with_names`, `moved_contact_stays_on_the_phone`, `foreign_deleted_and_unknown_books_answer_alike` and `phone_cannot_rename_or_add_a_book`. Add creating, renaming, deleting and restoring, their tools and the addresses in one pull request.
- [x] 7.3 Start with `account_export_holds_my_added_books` and `household_export_holds_only_what_everyone_sees`.

## 8. Address books on web and in Hub

About 450 lines. A person keeps the club's numbers apart from the family's.

- [x] 8.1 Start with "adds a book that only you see", "offers every book in the form, the import and the move", "says the book of each contact", "keeps a hidden book hidden after a reload", "says how many contacts go and that they can come back" and "restores a book", at 360 pixels and with an axe check. Move the window with deleted lists from Tasks into `@stube/ui` as `RestoreDialog` and use it in both.
- [x] 8.2 Start with the Hub test "adds a contact to an added book inside Hub". Let Hub save the new object type.

## 9. Tasks in the phone's reminders

Four pull requests, about 450 lines each: reading `VTODO`, the address to read from, writing
to it, and the questions and dates that go with phone text. A person ticks off
milk in the shop with the phone's own app.

- [x] 9.1 Start with `changing_a_task_keeps_every_other_line`, `reads_tasks_of_common_phones` and `refuses_what_is_not_one_task` in `stube-ical`.
- [x] 9.2 Start with `phone_finds_every_list_with_its_name`, `a_task_reads_as_on_the_web`, `foreign_deleted_and_unknown_lists_answer_alike`, `a_task_that_moved_cannot_be_followed`, `removed_member_gets_nothing`, `phone_cannot_rename_or_add_a_list` and `a_phone_asks_within_limits`. Add `/dav/tasks/`, to read only.
- [x] 9.3 Start with `task_from_the_phone_is_on_the_web`, `web_change_keeps_notes_and_alarms`, `phone_completes_a_weekly_task`, `other_repeats_are_kept`, `a_phone_and_the_web_at_once`, `an_undo_never_meets_a_new_task`, `a_moved_task_takes_its_notes_and_no_link`, `a_phone_writes_only_where_it_may` and `notes_reach_no_record`. Keep what a phone writes, also in exports and after leaving.
- [x] 9.4 Start with `alarms_at_a_fixed_time_move_with_the_date`, `phone_notes_are_in_the_question`, "says that notes from the phone go along" and "says why another repeat cannot be ticked off here", the last two on web and in Hub. Ask before phone text gets a larger audience, always when an assistant moves a task with a reminder. Refuse to tick off other repeats. Move alarms with a fixed time.

## 9a. Bring back what was deleted

About 550 lines, in two pull requests. The phone deletes for 30 days, but no screen offers the way back. A person sees
in each list what was deleted lately and brings it back.

- [x] 9a.1 Start with `deleted_on_the_phone_comes_back_with_its_notes`, `cleared_tasks_are_one_row`, `deleted_tasks_of_a_private_list_stay_unknown`, `a_task_that_a_phone_moves_is_not_deleted` and `a_deletion_ends_after_30_days`. Read the deletions of a list on REST and MCP.
- [x] 9a.2 Start with "restores what a phone deleted" and "says when it is too late" on the web. Add **Recently deleted** to each list, with `RestoreDialog`.
- [x] 9a.3 Start with the same two tests in Hub. Add **Recently deleted** to each list, with the choice sheet.

## 10. Connect the reminders

About 250 lines. A person has their lists on the phone without typing an address.

- [x] 10.1 Start with `setup_adds_the_tasks_account` and the tests of **Connect a phone** for Tasks, on web and in Hub. Add Tasks to the setup by QR code and by hand, and the button to both screens.

## 11. Share a list or a book through an assistant or the API

Two pull requests, Contacts and Tasks, about 300 lines each. A chosen member can see or change
"Move house" or "Club". Group 12 goes out with them: until then the screens call every added one
"Only you".

Requires: several-calendars group 8 ("Share a calendar over the API and through an assistant")

- [x] 11.1 For books, start with `chosen_member_sees_and_others_do_not`, `whole_household_without_guests`, `private_and_household_cannot_be_shared`, `viewer_changes_nothing`, `ended_share_answers_like_an_unknown_one`, `share_parity`, `share_question_says_how_much_becomes_visible` and `guest_export_leaves_out_what_is_shared`. Give `Added` the share roles, `seen_by` and the people.
- [x] 11.2 The same for lists.

## 12. Share on web and in Hub

Two pull requests, Contacts and Tasks on web, then Hub's native Tasks, about 350 and 400 lines.

Requires: several-calendars group 9 ("Share a calendar on web and in Hub")

- [x] 12.1 Start with "names who gains sight and how many", "clears the list after its share ends" and "opens without Save when I can only see it", in each. Use `SharePanel`.

## 13. Shared lists and books on the phone and without their owner

About 400 lines. Others keep what was shared when its owner leaves.

Requires: several-calendars group 10 ("Shared calendars on the phone"); several-calendars group 11 ("Shared calendars without their owner")

- [x] 13.1 Start with `can_see_is_read_only_on_the_phone` and `ended_share_leaves_the_phones_list`, for both.
- [x] 13.2 Start with `shared_one_outlives_its_owner`, `take_over_parity`, `second_take_over_conflicts` and `household_export_holds_only_what_everyone_sees`, for both, and "offers to take over" on the screens.

## 14. Show that it holds

About 100 lines of guide and results.

- [ ] 14.1 With synthetic data on two phones, web and Hub: go through the proof in the proposal. On each phone complete a weekly task, and try to rename a list. On an iPhone that was set up before with Calendar and Contacts, install a new file with Tasks: each account is there once. On Android use both buttons for DAVx5. Record versions and results in #1828 and #1830.
- [ ] 14.2 Run `make check`, the `verify` skill and applicable CI.
