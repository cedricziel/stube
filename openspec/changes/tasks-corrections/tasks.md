# Tasks

Requires: tasks-shopping group 3 ("Expose groceries over REST and MCP").

Start each task with the named failing test. Land groups in order, one PR each. Server tests are in `server/crates/stube/tests/task_corrections.rs`.

## 1. Rename an item over REST and MCP

- [x] 1.1 `edit_item_parity` covers the new name, invalid input, stale revisions and missing IDs. Regenerate clients with make api-client.
- [x] 1.2 `edit_denied_and_retried` covers guests, another household and replays with the same key.

## 2. Edit a chore over REST and MCP

- [x] 2.1 `edit_chore_parity` covers the new values, invalid input, stale revisions and missing IDs, and proves completion moves the chore revision. Extend `edit_denied_and_retried`. Regenerate clients.
- [x] 2.2 `demoted_caller_cannot_edit_after_open` in `server/crates/stube-tasks/src/tests/chores.rs` proves an editor demoted mid-request changes nothing.

## 3. Delete and undo over REST and MCP

- [x] 3.1 `delete_and_undo_parity` covers items, chores, position, stale revisions and repeated undo.
- [x] 3.2 `deletion_denied_and_retried` covers revoked access, another household and replays. `deleted_tasks_leave_export_and_resolution` in `stube-tasks` covers export and object resolution. Regenerate clients.
- [x] 3.3 `demoted_caller_cannot_delete_or_restore_a_chore_after_open` rechecks the caller once the chore rows are locked.

## 4. Clear completed and purge expired deletions

- [x] 4.1 `clear_completed_and_undo` covers one list only and undo; extend `deletion_denied_and_retried`.
- [x] 4.2 `purge_removes_expired_deletions` covers the daily job and the 30-day limit on undo. Regenerate clients.

## 5. Delete an empty list

- [x] 5.1 `delete_empty_list_parity`, `delete_list_refusals` and `undo_revives_list` cover every refusal, denial, retry and the revived list. Regenerate clients. Update the stube-module skill.

## 6. Web

- [x] 6.1 `correct a task` in `web/test/corrections.test.ts` covers lost replies, conflicts, removed tasks, denial and axe. Update `docs/household-tasks.md`.
- [x] 6.2 `delete and undo`, `clear completed` and `delete a list` cover the same for removals. Update the guide.

## 7. Stube Hub

- [x] 7.1 `correct an item and a chore` and `older server hides corrections` in `test/tasks_corrections_test.dart` cover lost replies, conflicts, removed tasks, denial and the hidden actions. Update `docs/household-tasks.md`.
- [x] 7.2 `delete, undo and clear`, `delete a list` and `a list removed elsewhere gives way to another` cover removals. Update the guide.

## 8. Search

- [x] 8.1 `tasks_are_searchable`, `search_follows_delete_and_undo`, `search_hides_tasks_from_guests` and `existing_tasks_are_indexed` in `server/crates/stube/tests/task_search.rs`.

## 9. Search results in Hub

- [x] 9.1 `a task result opens its list` and `a shown list is replaced by the searched one` cover Hub search routing and revoked access.
- [ ] 9.2 Run the focused checks, the verify skill and every applicable required CI check.
- [x] 9.3 `a_task_in_its_list_and_an_appointment_on_its_day_are_read`, `any_other_query_is_refused` and `a_pasted_address_opens_its_item` cover pasted addresses of tasks and appointments in Hub.

## 10. Client review fixes

- [x] 10.1 `correct a task`, `a renamed list keeps the typed name`, `cleared counts come from the server`, `focus follows a save and a delete`, `typing survives another member completing the task` and `a lost delete reply tells one story` cover conflicts, counts, focus, kept typing and lost replies on web.
- [x] 10.2 `correct an item and a chore`, `stale rename`, `an assignee who left is cleared from the open form`, `cleared counts come from the server`, `cancel waits for an unconfirmed change`, `a lost delete reply tells one story` and `rows of a deleted list never show under another` cover the same in Hub.

## 11. The address of a task

- [x] 11.1 Web: `address.test.ts` covers the row in view, the mark, the focus and what has no row; `a_task_opens_at_its_row` in `objects.test.ts` covers search and `today_shows_what_is_left_and_what_is_due` covers Home.
- [x] 11.2 Hub: the native Tasks screen does the same. `a_found_task_is_in_view_and_marked`, `the_keyboard_goes_on_from_the_found_task`, `a_touch_on_the_found_task_still_does_what_it_says`, `a_list_opens_as_usual_without_a_task_to_show` and `a_task_being_changed_keeps_its_place` cover the row and search; `an_event_opens_its_short_view_and_a_task_its_list` covers Home.
