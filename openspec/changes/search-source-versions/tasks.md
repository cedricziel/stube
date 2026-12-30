# Tasks

One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. SDK and record

- [x] 1.1 `SearchSource::version` (default 1; 0 is refused); prove with `search::tests::a_source_declares_its_document_version` and `search::tests::a_document_version_of_zero_is_refused` (stube-sdk).
- [x] 1.2 Migration `0006_search_source_versions` (RLS, purge with the household and with the module); prove with `schema::search_tables_enforce_tenant_rls` and the household and module purge tests.

## 2. The job

- [x] 2.1 One run per raised type, recorded in the same transaction, never repeated; prove with `versions::tests::a_raised_version_starts_one_reindex_of_its_kind`, `versions::tests::the_run_is_not_repeated_after_a_poll_a_restart_or_a_fresh_failure` and `versions::tests::several_raised_versions_give_one_run_per_kind`.
- [x] 2.2 No run for a household without documents, or at its recorded version; a lower record with documents starts one; an active run delays it; other households untouched; prove with `versions::tests::a_household_without_documents_gets_no_run_now_or_later`, `a_kind_at_its_recorded_version_is_left_alone`, `a_lower_record_with_documents_starts_a_run` and `a_run_still_active_for_the_kind_delays_the_rebuild_instead_of_failing_the_poll`.
- [x] 2.3 A run for one type does not use up the refold job's whole-household reindex; prove with `versions::tests::a_run_for_a_kind_does_not_use_up_the_refold_runs_reindex`.

## 3. Photos

- [x] 3.1 Photos declares version 2; an old photo document is found by `März` with nobody acting, once; prove with `photos_search::an_old_photo_document_is_found_by_the_german_month_without_anyone_acting`.

## 4. Files

- [x] 4.1 Files declares version 2 for `files/file` and `files/folder`; an indexed Mac helper file is gone with nobody acting, the real file stays; prove with `http::tests::indexed_helper_files_go_when_files_raises_its_version_without_anyone_acting` (stube `--test search`).

## 5. Runs that finish together and runs that give up

- [x] 5.1 Two runs of different types finishing together take the settings row exclusively from the start and do not deadlock; prove with `reindex::tests::runs_of_two_types_finishing_together_do_not_deadlock`.
- [x] 5.2 A run the job started that failed starts again an hour later, the wait doubling up to a day; a manager's failed run is left alone; prove with `versions::tests::a_run_the_job_started_and_that_failed_starts_again_an_hour_later`, `the_wait_grows_with_each_failure`, `a_source_that_always_fails_is_tried_once_a_day_at_most` `a_run_a_manager_started_and_that_failed_is_left_to_the_manager` and `a_failed_run_of_a_type_without_documents_starts_again_too`.
- [x] 5.3 A run whose job ended is failed (so it no longer blocks a manual run) and then waits like any failed run; a run just started is not taken for one; prove with `versions::tests::a_run_whose_job_ended_is_failed_so_it_neither_blocks_nor_stays_running` and `a_run_just_started_is_not_taken_for_one_whose_job_ended`.

## 6. Runs of the core are its own work

- [x] 6.1 Only a person's run is announced and has a state to read; prove with `contacts_private::runs_the_core_starts_are_not_announced` and `reindex::tests::emits_completed_event`.
- [x] 6.2 A person's run has its own kind of job, `core.search-run`, and may be active beside a run of the core (migration `0009_search_runs_side_by_side`, schema only; its header states the rollback); prove with `reindex::tests::a_person_can_start_a_run_beside_one_of_the_core`, `reindex::tests::a_run_queued_by_an_older_server_still_ends` and `versions::tests::a_persons_run_is_failed_only_when_its_job_ended`.

## 7. A rebuild gives way

- [x] 7.1 What people change is written before the documents of a rebuild (`household-paperwork` group 6); prove with `index::tests::a_rebuild_gives_way_to_what_people_change`, `a_waiting_change_keeps_its_turn_when_a_rebuild_reaches_it` and `a_rebuild_replaces_an_indexed_revision_that_waits_again`.

## Spec amendments

- `search-and-activity` `design.md` (D4 steps 1 and 3, problem types, "Events and jobs") and `specs/search/spec.md` ("Concurrent reindex", "Reindex runs can be inspected"): what the requirement "Runs of the core are its own work" says.
