# Tasks

Group 1 is #1944. Groups 2 and 3 are one PR each, commit scope `files`. Each task names the failing test that proves it, written first.

## 1. Share the sandbox launcher client (#1944)

- [x] 1.1 The client moves into the helper crate `stube-sandbox`; prove with `stube-sandbox` `run_tests::*` and the unchanged Photos derive tests.

## 2. A PDF is found by its words

- [ ] 2.1 `stube-photos-sandbox` accepts the stage `pdf-text`; `stube-sandbox` gains `Request::quiet` (no helper diagnostic in the log); prove with `stube_sandbox::run_tests::a_quiet_run_logs_nothing_of_the_decoders_messages` and the launcher's `validate_request` test for the stage.
- [ ] 2.2 Migration 12 `content_text` (household and hash, RLS, rollback stated) and the purge test; prove with `purge_modules` (a row in the new table) and `content_text::tests::a_row_is_held_per_household_and_hash`.
- [ ] 2.3 The extraction of one blob and its statuses (`text`, `no-text`, `protected`, `too-big`, `failed`, `not-pdf`), with no text, name or message in any log line; prove with `pdf_text::tests::a_text_pdf_gives_its_words`, `a_scan_is_no_text`, `a_protected_pdf_is_protected`, `a_file_that_is_not_a_pdf_is_not_read_and_not_logged` (including an age-encrypted file named `.pdf`), `a_hostile_pdf_is_stopped` and `nothing_of_the_document_reaches_the_log`.
- [ ] 2.4 The document body takes the stored text; prove with `search::tests::a_pdf_document_holds_its_stored_text` and, through the real server, `files_pdf_search::the_owner_and_a_sharee_find_it_and_a_third_member_does_not`, `ending_the_share_hides_the_file_and_its_sentence_at_once` and `another_households_copy_of_the_same_file_is_not_found`.
- [ ] 2.5 The recurring job `files.pdf-text`: bounded runs, one at a time, resumable, backlog, edit, rename, move, delete, sweep, a raised extractor version at the same pace, scratch pressure pausing it; prove with `pdf_text::tests::a_run_takes_at_most_twenty_files`, `the_backlog_is_worked_off_over_several_runs`, `an_edit_replaces_the_words_and_a_rename_keeps_them`, `a_delete_removes_the_document_and_sweeps_the_text`, `a_raised_version_re_extracts_keeping_the_old_text_meanwhile` and `scratch_pressure_pauses_the_job_and_not_an_upload`.
- [ ] 2.6 The counter by status; prove with `pdf_text::tests::the_counter_counts_scans_by_status`.
- [ ] 2.7 `poppler-utils` in `deploy/image/runtime-packages.txt`; the guide `docs/files-search.md` (what is found, scans, protected, very long, the storage figure) with a doc test; update the `stube-module` skill if the pattern changes; measure 100 fixture PDFs and record time and size in the PR.

## 3. Later (separate changes)

- [ ] 3.1 Office documents in the same table and job.
- [ ] 3.2 Reading scans (OCR), starting from the `no-text` rows.
