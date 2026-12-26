# Tasks

One group, one PR, commit scope `core`. Each task names the failing test that proves it, written first.

## 1. SDK and record

- [x] 1.1 `SearchSource::version` (default 1; 0 is refused); prove with `search::tests::a_source_declares_its_document_version` and `search::tests::a_document_version_of_zero_is_refused` (stube-sdk).
- [x] 1.2 Migration `0006_search_source_versions` (RLS, purge with the household and with the module); prove with `schema::search_tables_enforce_tenant_rls` and the household and module purge tests.

## 2. The job

- [x] 2.1 One run per raised type, recorded in the same transaction, never repeated; prove with `versions::tests::a_raised_version_starts_one_reindex_of_its_kind`, `versions::tests::the_run_is_never_repeated_after_a_poll_a_restart_or_a_failed_run` and `versions::tests::several_raised_versions_give_one_run_per_kind`.
- [x] 2.2 No run for a household without documents, or at its recorded version; a lower record with documents starts one; an active run delays it; other households untouched; prove with `versions::tests::a_household_without_documents_gets_no_run_now_or_later`, `a_kind_at_its_recorded_version_is_left_alone`, `a_lower_record_with_documents_starts_a_run` and `a_run_still_active_for_the_kind_delays_the_rebuild_instead_of_failing_the_poll`.
- [x] 2.3 A run for one type does not use up the refold job's whole-household reindex; prove with `versions::tests::a_run_for_a_kind_does_not_use_up_the_refold_runs_reindex`.

## 3. Photos

- [x] 3.1 Photos declares version 2; an old photo document is found by `März` with nobody acting, once; prove with `photos_search::an_old_photo_document_is_found_by_the_german_month_without_anyone_acting`.

## 4. Files

- [x] 4.1 Files declares version 2 for `files/file` and `files/folder`; an indexed Mac helper file is gone with nobody acting, the real file stays; prove with `http::tests::indexed_helper_files_go_when_files_raises_its_version_without_anyone_acting` (stube `--test search`).
