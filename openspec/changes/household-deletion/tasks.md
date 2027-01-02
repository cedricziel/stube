# Tasks

Groups 2 to 6 are one PR each; groups 2 and 3 are two each, to stay small. Group 5 merges only when groups 2 and 6 are ready, so that nothing is deleted while the dialog says something else or nobody can undo it.

## 1. Plan

- [x] 1.1 Give household deletion one owner and one time, and point the other changes here. Run `make spec-check`.

## 2. Bring a deleted household back

- [x] 2.1 Start with `deleting_a_household_revokes_what_opens_it`, `a_deleted_households_waiting_job_does_not_run` and `another_households_links_and_passwords_stay`. Revoke share links, app passwords, access tokens and open invitations in the transaction that deletes the household, and again when it is restored. Cover every other way in as well: service accounts, pending device sign-ins and handoffs, and connected assistants.
- [x] 2.2 Start with `restored_household_opens_again_for_its_members`, `restore_does_not_bring_links_or_app_passwords_back`, `restore_refuses_an_active_or_unknown_household` and `deleted_households_are_listed_with_their_day`. Add `stube admin deleted-households` and `stube admin restore-household <id>`, and describe them for whoever runs the server.

## 3. Delete the rows

- [x] 3.1 Start with `sweep_empties_every_table_with_a_household_id`, `sweep_leaves_the_other_household`, `sweep_refuses_an_active_household`, `sweep_covers_a_module_that_is_not_installed` and `restore_refuses_a_household_whose_purge_started`. Add `purge_started_at` and the sweep of D3. Nothing calls it yet.

## 4. Delete the files

- [x] 4.1 Start with `no_object_or_staging_file_is_left`, `same_content_elsewhere_stays`, `deleting_files_twice_is_harmless` and `a_mounted_folder_keeps_its_files`. Delete the household's prefix and staging folder. Nothing calls it yet.

## 5. Switch it on

- [x] 5.1 Start with `a_household_goes_after_30_days`, `it_stays_before_that`, `time_starts_with_the_update_for_older_deletions`, `an_interrupted_purge_finishes`, `one_failure_does_not_stop_the_others`, `a_purge_waits_for_a_storage_that_is_away`, `a_second_deletion_starts_the_30_days_again`, `an_old_purge_setting_is_ignored_with_a_warning` and `the_log_names_no_content`. Add `tracked_since`, the last day in the list of `deleted-households`, and the daily job, and ignore `household_purge_after_days`.
- [x] 5.2 Prove the whole with `a_modules_own_purge_runs_first` and `a_deleted_household_leaves_nothing`: two households with the same person and the same content, one deleted. No row of any table contains its ID, neither of its folders exists, and the rows and files of the other are the same as before.
- [x] 5.3 Remove the two subscribers that wait for `dev.stube.core.household.deleted`, and their jobs, in `stube-search` and `stube-notify`. Document the `ParityExemption`.

## 6. Say what happens

- [ ] 6.1 Start with `the_dialog_says_30_days_and_who_can_undo` in both languages. Change the dialog and the guide: access ends at once, the data goes after 30 days, who can undo it until then, and that backups and copies on devices stay. Update the modules skill.
- [ ] 6.2 Run the focused checks and the `verify` skill.
