# Tasks

One PR per group, in order. Each test is written first and fails. Web tests are Vitest in `server/crates/stube-photos/web/tests/`.

## 1. Details that only fill gaps (scope `photos`)

Unblocks group 4: an import could otherwise replace a photo's own date.

- [x] 1.1 Read and write `stube:supplement` in `stube-xmp`; prove with `parse::tests::reads_the_supplement_mark`.
- [x] 1.2 Rank a supplement after the photo's own values; prove with `precedence::tests::a_supplement_only_fills_gaps`, `a_supplement_dates_a_photo_before_its_name_does`, `an_override_beats_a_supplement`.
- [x] 1.3 Prove the stored result with `extract::tests::a_supplement_fills_only_what_the_photo_lacks`.

## 2. Read an export (scope `photos`)

Unblocks group 3. Reads only; nothing is sent.

- [x] 2.1 Read folders and ZIP parts within the limits of D2; prove with `tests/browser/library-source.browser.test.ts` (`merges_parts`, `refuses_unsafe_paths`, `refuses_a_bomb`, `stops_at_the_claimed_size`, `names_a_broken_zip`).
- [x] 2.2 Match details, find albums and sort out what is left out; prove with `library-export.test.ts`.

## 3. Preview an export (scope `photos`)

Unblocks groups 4 and 5. Asks what Stube has; stores nothing.

- [x] 3.1 Hash, look up and preview; prove with `library-import.test.ts` (`preview_counts_what_is_known`, `nothing_to_import_is_said`).

## 4. Import (scope `photos`)

- [x] 4.1 Create private files with their details first; prove with `details_go_before_the_picture`, `shared_home_imports_nothing`, `identical_bytes_are_sent_once`, `a_taken_name_gets_a_piece_of_the_hash`, `an_existing_xmp_stays`, `switched_household_stops`.
- [x] 4.2 Fill albums; prove with `copies_join_every_album`, `a_shared_album_is_never_used`, `a_second_run_uses_the_same_album`.
- [x] 4.3 Stop, continue and account for everything; prove with `continue_sends_only_the_rest`, `lost_create_keeps_its_key`, `full_storage_stops`, `picking_the_export_again_sends_only_the_rest`, `receipt_adds_up`.

## 4a. Say which copies are the person's own (scope `photos`)

Unblocks 4b. Found in review: a Live Photo's video never counted as imported, and shared pictures counted as the person's.

- [x] 4a.1 Answer `own` from the lookup; prove with `lookup::tests::own_answers_the_still_for_a_live_photo_clip`, `own_leaves_out_what_others_share`, `own_omits_hidden_and_trashed_copies` and `photos_parity::photos_lookup_own_copies_match_rest`.

- [x] 4a.2 Leave files on an external mount out of `own`; prove with `lookup::tests::own_leaves_out_an_external_mount_at_home`.

## 4b. Count only what is the person's (scope `photos`)

- [x] 4b.1 Count Live Photo videos and own copies; prove with `library-import.test.ts` (`both_halves_count_as_imported_at_once`, `a_second_import_sends_neither_half`, `a_pair_from_a_phone_backup_is_known`, `a_pair_made_after_the_lookup_still_joins`, `get_an_own_copy`).
- [x] 4b.2 Stop when the session ends, and call nothing done that Photos does not show; prove with `an_ended_session_stops_and_continue_goes_on`, `late_photos_without_an_album_are_not_done`.

## 4c. Match details and albums with more care (scope `photos`)

- [x] 4c.1 Take only details that are certainly the picture's; prove with `library-export.test.ts` (`a_cut_name_needs_the_title_to_agree`, `a_title_may_be_cut_and_have_characters_replaced`, `an_edited_copy_takes_the_details_of_its_own_original`).
- [x] 4c.2 Merge parts by path, leave out a Mac's own files and keep album titles steady; prove with `one_path_in_two_parts_is_one_picture`, `details_repeated_in_two_parts_keep_the_trash_mark`, `different_pictures_at_one_path_keep_their_own_details`, `what_a_mac_adds_is_left_out`, `an_album_keeps_its_title_without_the_other_part`.

## 4d. Claim nothing about parts and files nobody read (scope `photos`)

Found in a second review: other archives and unfinished downloads were skipped silently and the end still said that all is done.

- [x] 4d.1 Name unread parts and gaps in part numbers; prove with `library-source.test.ts` (`an_unfinished_download_or_another_archive_is_a_part_nobody_read`, `gaps_in_part_numbers_are_named`) and `library-import-dialog.test.ts` (`an_unfinished_part_and_a_gap_are_said_at_every_step`).
- [x] 4d.2 Give everything left out a reason, and match names cut by bytes; prove with `library-export.test.ts` (`everything_left_out_has_a_reason_and_unknown_types_are_listed`, `what_shares_the_name_of_a_trashed_picture_is_named`, `a_name_may_be_cut_by_its_bytes_or_before_its_accents_were_joined`).
- [x] 4d.3 Store the name Photos can show, and outlast another tab; prove with `library-import.test.ts` (`the_name_photos_can_show_is_stored`, `another_tab_that_is_always_first_makes_nothing_fail`).

## 4e. Details for pictures that are in Stube already (scope `photos`)

Found in the second review: after a damaged part was downloaded again, its details were never written, and the dialog said that everything was in Stube.

- [x] 4e.0 Find where the own copies lie and what is beside them, reading only; prove with `library-stored.test.ts` (`copies_are_found_with_what_lies_beside_them`).
- [x] 4e.1 Write the details beside the person's own stored picture, or say why not; prove with `library-details.test.ts` (`details_from_a_part_that_was_damaged_come_with_the_second_run`, `a_picture_from_a_phone_backup_gets_details_beside_it`, `an_xmp_file_that_is_there_stays_and_is_said`, `an_xmp_file_that_appears_in_between_stays`, `another_tab_that_wrote_the_same_details_is_no_other_file`, `nothing_is_written_where_others_can_see_it`, `a_live_photo_from_a_phone_gets_details_once`, `a_stored_video_keeps_the_details_beside_it_and_its_date_is_not_claimed`, `a_picture_photos_was_slow_with_still_gets_its_details`, `a_failed_write_can_be_tried_again`).
- [x] 4e.2 Offer it in the preview and withhold "everything" where it is not true; prove with `library-import-dialog.test.ts` (`details_for_stored_pictures_are_offered_and_what_gets_none_is_said`).
- [x] 4e.3 Repeat the two runs and the phone backup in a real browser against a disposable server: the date and caption appear in Photos after the second run.

## 4f. Answers that keep details private and an editor's file first (scope `photos`)

Found in a third review. Unblocks 4g: details could reach people who see a picture through a share, and hid an editor's XMP file.

- [x] 4f.1 Tell the owner whether anyone else sees a picture; prove with `assets::tests::seen_by_others_tells_the_owner_of_every_kind_of_share`, `seen_by_others_is_only_told_of_what_stube_stores_at_home` and `photos_parity::photos_get_asset_matches_rest`.
- [x] 4f.2 Let an XMP file without the mark win under either name; prove with `extract::tests::an_editors_sidecar_wins_over_a_supplement_in_either_order` and `a_supplement_that_an_editor_rewrote_counts_as_the_editors`.
- [x] 4f.3 Keep a file from an upload link behind the imported details; prove with `photos_sidecar_writers::an_upload_link_never_gets_ahead_of_the_owners_details`, `whoever_may_edit_the_folder_gets_ahead_and_a_viewer_does_not`, `extract::tests::an_unknown_writer_keeps_the_order_by_name` and `photos_sidecar_writers::a_raised_version_floor_does_not_put_an_upload_link_ahead`.
- [x] 4f.5 Store who wrote the content of a file (scope `files`, migration 17, after migration 16 of `files-note-versions`); prove with `stube-files` `events::file_data_says_who_wrote_the_content`, `copy::a_copy_keeps_who_wrote_its_content` and `uploads::note_versions::an_earlier_save_comes_back_with_its_writer`, and in Photos `ingest::tests::a_sidecar_whose_writer_becomes_known_is_read_again`.
- [x] 4f.4 Count no link that opens nothing (scope `core`); prove with `stube-authz` `list::tests::a_link_that_opens_nothing_is_not_listed`.

## 4g. Say no more than is true, and show nothing to somebody new (scope `photos`)

Found in the third review. A person deletes their old copy because of these sentences.

- [x] 4g.1 Count unreadable JSON files and withhold both "everything" sentences; prove with `library-import-dialog.test.ts` and `library-export.test.ts`.
- [x] 4g.2 Give no details on a cut-off name that could mean another picture, and none to a stored picture; prove with `library-export.test.ts` and `library-details.test.ts`.
- [x] 4g.3 Write nothing for a picture that others can see, also when it is shared after the preview; prove with `library-details.test.ts` and `library-stored.test.ts`.
- [x] 4g.4 Go on when one stored picture has no answer, and keep the hashes when the connection fails; prove with `library-stored.test.ts` (`one_that_keeps_failing_does_not_end_the_others`) and `library-details.test.ts`.
- [x] 4g.5 Name kept dates and changed files, and list folders 200 at a time; prove with `library-details.test.ts` and `library-stored.test.ts` (`changed_content_is_not_called_a_live_photo`).

## 5. Import an exported library on the web (scope `photos`)

A person can import their library.

- [x] 5.1 Add the dialog and its receipt, and its entry; prove with `library-import-dialog.test.ts` and `tests/browser/library-import.browser.test.ts` (ZIP parts from choice to receipt, keyboard, phone width).
- [x] 5.2 Write `docs/photos-import-library.md` with a capture of the preview made from synthetic data.
- [x] 5.3 Import a synthetic export in a real browser against a disposable server, interrupt it, resume it and compare bytes, dates, places, captions, albums and what a second member sees. Run the focused checks and the `verify` skill.
- [x] 5.4 Say what is missing, announce phases only and keep progress cheap; prove with `library-import-dialog.test.ts` (`a_damaged_part_is_said_at_every_step`, `only_damaged_parts_are_not_called_empty`, `a_file_that_is_not_imported_is_said_at_every_step`, `details_without_their_picture_are_said`, `nothing_new_is_said_only_for_what_is_there`, `only_phases_are_announced_and_progress_stays_cheap`) and `the_summary_waits_for_the_end_of_a_run`.
- [x] 5.5 Import a Live Photo in a real browser against a disposable server with pairing on: first import, repeat import, and a pair that a phone backup stored before.
