# Tasks

Group 1 is #1944. Groups 2 and 3 are one PR each, commit scope `files`. Each task names the failing test that proves it, written first.

## 1. Share the sandbox launcher client (#1944)

- [x] 1.1 The client moves into the helper crate `stube-sandbox`; prove with `stube-sandbox` `run_tests::*` and the unchanged Photos derive tests.

## 2. A PDF is found by its words

- [x] 2.1 `stube-photos-sandbox` accepts the stage `pdf-text`; `stube-sandbox` gains `Request::quiet` (no helper diagnostic in the log) and `Failure::Exited`; prove with `stube_sandbox::run_tests::a_quiet_run_logs_nothing_of_the_decoders_messages`, `a_failing_decoders_exit_code_is_reported` and the launcher's `a_request_for_each_known_stage_is_valid_and_an_unknown_one_is_not`.
- [x] 2.2 Migration 13 `content_text` (household and hash, RLS, rollback stated) and the purge test; prove with `purge_modules` (a row in the new table) and `tests/content_text.rs::a_row_is_held_per_household_and_hash`.
- [x] 2.3 The extraction of one blob and its statuses (`text`, `no-text`, `protected`, `too-big`, `failed`, `not-pdf`), with no text, name or message in any log line; prove with `tests/pdf_text.rs`: `a_text_pdf_gives_its_words`, `a_scan_is_no_text`, `a_protected_pdf_is_protected`, `a_file_that_is_not_a_pdf_is_not_read_and_not_logged`, `a_hostile_pdf_is_stopped`, `a_text_with_nul_is_stored_without_it` and `nothing_of_the_document_reaches_the_log`.
- [x] 2.4 The document body takes the stored text at a revision above the same file without it; prove with `search::tests::words_outrank_the_document_without_them_and_a_new_version_outranks_any_words` and, through the real server, `files_pdf_search::the_owner_and_a_sharee_find_it_and_a_third_member_does_not`, `ending_the_share_hides_the_file_and_its_sentence_at_once` and `another_households_copy_of_the_same_file_is_not_found`.
- [x] 2.5 The recurring job `files.pdf-text`: bounded runs, one at a time, resumable, backlog, edit, rename, move, delete, sweep, a raised extractor version at the same pace, scratch pressure pausing it; prove with `tests/pdf_text.rs`: `a_run_takes_at_most_twenty_files`, `the_backlog_is_worked_off_over_several_runs`, `a_file_that_cannot_be_read_does_not_hold_back_the_others`, `a_storage_that_is_away_for_a_while_loses_no_file_for_good`, `a_file_that_keeps_the_launcher_busy_goes_behind_the_others_after_three_pauses`, `a_read_that_goes_through_starts_the_count_again`, `content_text::a_deferred_file_keeps_its_old_words_and_comes_back_after_its_time`, `an_edit_replaces_the_words_and_a_rename_keeps_them`, `a_delete_removes_the_document_and_sweeps_the_text`, `a_raised_version_re_extracts_keeping_the_old_text_meanwhile` and `scratch_pressure_pauses_the_job_and_not_an_upload`.
- [x] 2.6 The counter by status; prove with `tests/pdf_text.rs::the_counter_counts_scans_by_status`.
- [x] 2.7 `poppler-utils` in `deploy/image/runtime-packages.txt`; the guide `docs/files-search.md` with its test `stube-files/tests/search_guide.rs`; the real-`pdftotext` tests of `tests/pdf_text.rs` (`real_*`, run with `--ignored` in the server image) including the 100-PDF measurement, recorded in the PR.

## 3. Later (separate changes)

- [x] 3.1 Office documents in the same table and job: DOCX and ODT with `household-paperwork` group 5.
- [ ] 3.2 Reading scans (OCR), starting from the `no-text` rows: planned in the change `files-search-scans`.
