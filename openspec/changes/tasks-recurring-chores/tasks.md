# Tasks

Requires: tasks-shopping group 5 ("Shop from two phones").

Start each task with the named failing test. Land groups in order, one PR each.

## 1. Keep assignments in the household

- [x] 1.1 `chores_isolated_and_purged`, `mixed_chore_resolution_hides_denials`, `account_exports_omit_chores` and `chore_export_hides_ineligible_assignee` cover schema, authorization, resolution and export. Update stube-module.
- [x] 1.2 `assign_current_editor_only` and `guest_cannot_read_or_assign` prove the shared service checks before exposing assignments.

## 2. Assign a weekly chore

Use the same SDK 1.17 transactional replay as shopping group 3, including authorization before replay.

- [x] 2.1 `add_and_list_chores_parity` and `retry_chore_creation_once` exercise REST and MCP including denial and invalid input. Regenerate clients with make api-client and check affected apps.

## 3. Complete one occurrence

- [x] 3.1 `complete_once_across_new_year`, `stale_completion_conflicts`, `take_over_unassigned`, `demoted_caller_cannot_complete_after_open` and `guest_and_foreign_completion_denied` prove the atomic service update.

## 4. Expose completion over REST and MCP

- [ ] 4.1 `completion_parity_and_retry` covers both interfaces and denied replay. Regenerate clients and check affected apps.

## 5. Show the next person and date

- [ ] 5.1 `weekly_chore_on_two_phones` and `denied_chore_clears_names` prove the mobile view, picker, completion and refresh. Update UI guidance and user instructions.
- [ ] 5.2 Run the synthetic two-phone proof across a date boundary, focused tests, web checks, make check, verify and all applicable required CI checks.
