# Tasks

One PR per group, in order. Tests are Vitest; each is written first and fails.

## 1. Shared upload package (scope `ui`)

Unblocks upload in Photos, which may not import from Files. Moves code only.

- [x] 1.1 Move the resumable transport, its resume loop and BLAKE3 hashing from Files to `@stube/upload`; prove with `web/packages/upload/test/upload.test.ts` (`sends_in_chunks_and_answers_the_blob`, `goes_on_from_the_server_offset_after_a_server_error`) and the existing Files tests, unchanged.
- [x] 1.2 Name `@stube/upload` in `.claude/skills/stube-ui/SKILL.md` as the way a module UI uploads; `make web-check` passes.

## 2. Photos upload queue (scope `photos`)

Unblocks groups 3 and 4. Tests in `server/crates/stube-photos/web/tests/`: `upload-destination.test.ts` for 2.1 and 2.2, `upload-queue.test.ts` for the rest.

- [x] 2.1 Accept or refuse files by type and extension; prove with `extension_decides_without_a_type`, `other_types_are_refused`.
- [x] 2.2 Find the destination; prove with `private_folder_is_reused`, `a_shared_or_linked_folder_is_passed_over_for_the_next_name`, `a_file_of_that_name_is_passed_over`, `shared_home_waits_for_upload_anyway`, `refused_check_sends_nothing`, `no_home_space_is_said`. The queue runs it for every batch (`check_runs_for_every_batch`, `cancelled_batch_creates_nothing`, in 2.3).
- [x] 2.3 Look up, upload and create each file; prove with `known_content_is_not_sent`, `identical_files_upload_once`, `unseen_copy_uploads_as_new`, `taken_name_is_renamed`, `lost_create_keeps_its_key`, `retry_after_sharing_does_not_use_the_shared_folder`, `retry_with_a_home_shared_since_waits_for_upload_anyway`, `busy_while_waiting_for_the_album`.
- [x] 2.4 Cancel, retry and name failures; prove with `cancel_leaves_the_others`, `too_large_fails_one_file`, `full_storage_fails_the_queued_files`, `more_files_keep_the_failed_rows`, `a_blob_the_server_dropped_is_sent_again`, `cancel_after_the_save_says_it_is_in_the_library`, `clear_empties_the_list_of_what_is_over`.
- [x] 2.5 Wait for the asset and add it to the album; prove with `known_content_joins_the_album`, `late_asset_retries_only_the_album_step`, `denied_add_keeps_the_photo`, `skipped_asset_is_a_failed_add`, `lost_add_keeps_its_key`.

## 3. Upload on the timeline (scope `photos`)

A member uploads from the timeline page. Tests in `server/crates/stube-photos/web/tests/upload-timeline.test.ts` unless named.

- [x] 3.1 Promote `UploadPanel` to `@stube/ui` and use it in Files; prove with `web/packages/ui/test/upload-panel.test.ts` (`rows_show_progress_and_failures`, `pause_is_optional`) and the existing Files tests. Add it to `stube-ui` (the `lists_every_component` test requires it) and `ui-components`.
- [x] 3.2 Add the button, drop and panel; prove with `button_uploads_chosen_files`, `drop_uploads_files`, `no_home_space_no_upload`, `shared_home_asks_first`, `finished_upload_appears_on_the_open_timeline`, `timeline_is_read_only_once_the_asset_exists`, `landed_upload_keeps_scroll_and_selection`, `clear_list_takes_the_panel_away`.
- [x] 3.3 Report to the tray and warn on leaving; prove with `closed_window_keeps_uploading`, `leaving_warns_only_while_uploading`.
- [x] 3.4 Check keyboard use and phone width in headless Chromium; prove with `tests/browser/upload.browser.test.ts`.
- [x] 3.5 Add "Upload from your computer" to `docs/photos-getting-started.md`.

## 4. Upload into an album (scope `photos`)

A member uploads straight into an album. Tests in `server/crates/stube-photos/web/tests/upload-album.test.ts`.

- [x] 4.1 Add upload to the Add photos dialog, after the audience note; prove with `contributor_uploads_into_a_shared_album`, `nothing_is_sent_before_the_note`.
- [x] 4.2 Stage dropped files in the dialog; prove with `drop_opens_the_dialog_and_waits`, `viewer_has_no_control_and_no_drop`.
- [x] 4.3 Show the album step's result and its retry; prove with `denied_add_is_told_and_retried_alone`.
- [x] 4.4 Add albums to the guide section from 3.5.
- [ ] 4.5 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes. The `verify` skill needs no update, because no endpoint is added.

## 5. What the real-server run showed (scope `ui`, `photos`)

- [x] 5.1 Keep the file name readable at phone width; prove with `web/packages/ui/test/browser/upload-panel.test.ts` (`a_long_message_never_hides_the_file_name`).
- [x] 5.2 Show "Preparing…" while a file is read; prove with the hash tests in `server/crates/stube-files/web/test/`, `preparing a file` in `upload-queue.test.ts` and `upload-panel.test.ts`.
- [x] 5.3 Count failed files in the overall line; prove with `web/packages/ui/test/upload-panel.test.ts`.
- [x] 5.4 Keep no "no home space" answer; prove with `server/crates/stube-photos/web/tests/upload-home-gained.test.ts`.

## 6. A list that leaves the photos visible (scope `ui`, `photos`)

- [x] 6.1 Keep the list to one line in Photos, opening on a failure and to at most a third of the window; prove with `web/packages/ui/test/upload-panel.test.ts` (`is_one_line_until_it_is_opened`, `opens_by_itself_for_a_failure_and_stays_closed_once_closed`, `lists_the_failed_first`) and `test/browser/upload-panel.test.ts` (`opens_to_at_most_a_third_of_the_window`).
- [x] 6.2 Refuse a file of 0 bytes; prove with `server/crates/stube-photos/web/tests/upload-queue.test.ts` (`an_empty_file_is_refused_and_not_sent`).

## 7. Names in a narrow panel (scope `ui`)

- [x] 7.1 In a narrow panel the bar, the message and Retry stand under the name; prove with `web/packages/ui/test/browser/upload-panel.test.ts` (`puts_what_a_row_says_under_its_name`, `keeps_the_cancel_button_at_its_size`).
