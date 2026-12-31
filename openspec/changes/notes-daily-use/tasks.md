# Tasks

Each group is one pull request under about 500 changed lines, in this order of value. Each task names the test that fails first. Groups 1 and 11 do not depend on each other.

Groups 3, 4, 7, 8 and 9 moved to the change `notes-app`, which gives Notes an app of its own. The numbers of the others stay.

## 1. Read a note formatted (scope `files`)

A member reads a recipe or a list as it is meant to look, on the web and in Hub.

- [x] 1.1 Turn the parsed text into fixed elements; prove with `web/test/note-view.test.ts` `headings_lists_checkboxes_and_tables_are_shown`, `html_in_a_note_is_text`, `a_script_link_is_text`, `a_picture_from_the_internet_is_a_link`, `deep_nesting_falls_back_to_the_source` and `properties_at_the_top_are_plain_text`.
- [x] 1.2 Show it in the viewer for members, with **Source**; prove with `a_note_opens_formatted_and_shows_its_source`, `without_access_nothing_is_shown`, `a_guest_sees_the_source`, an axe check, and in Chromium with the real bundle under the host's policy `clients/packages/stube_module/web/e2e/files-note.test.ts` `a_harmful_note_runs_and_loads_nothing`, `nothing_in_a_note_looks_like_a_control_of_stube`, `a_note_that_keeps_the_parser_busy_leaves_the_page_free` and `a_huge_note_lays_out_only_what_is_seen`.
- [x] 1.3 Check that a link opens outside Hub's page; prove with `files-note.test.ts` `a_link_in_a_note_leaves_the_page_alone`.
- [x] 1.4 Record the size the parser adds, amend `files`, update `docs/files-previews.md` with a new picture and run the `verify` skill.

## 2. Edit and share from the note (scope `files`)

Requires: notes-daily-use group 1

- [x] 2.1 Offer **Edit note** on the note's page to people who may edit; prove with `web/test/note-page.test.ts` `edit_starts_from_the_note_and_shows_the_saved_text` and `a_viewer_gets_no_edit`. Task 13.3 replaced the button and both tests.
- [x] 2.2 Edit a note whose folder is hidden; prove with `a_note_shared_alone_is_saved_in_place` and `a_conflict_without_a_folder_keeps_the_draft`, since task 13.3 `a_conflict_without_a_folder_keeps_the_text`.
- [x] 2.3 Offer **Share** with the shared panel; prove with `share_opens_the_sharing_panel_for_the_note` and `without_the_right_to_share_there_is_no_button`.

## 5. Tick a checkbox (scope `files`)

Requires: notes-daily-use group 2

- [x] 5.1 Change one sign in the source; prove with `web/test/note-tick.test.ts` `only_the_sign_changes`, `line_endings_stay` and `a_checkbox_in_a_code_block_is_none`.
- [x] 5.2 Save it for the version that was read; prove with `a_tick_is_saved_in_place`, `a_line_added_meanwhile_stays`, `a_line_that_is_gone_writes_nothing`, `quick_ticks_make_one_version`, `a_lost_answer_makes_no_second_version`, `a_viewer_cannot_tick` and `without_access_the_tick_goes_back`.
- [x] 5.3 Try it with two sessions and the assistant path on one household; prove with `server/crates/stube/tests/files_notes.rs` `a_tick_and_files_replace_keep_each_others_change`.

## 6. Leaving saves an existing note (scope `files`)

Requires: notes-daily-use group 2

Built directly after group 2, because editing from the note's page made it easier to lose text.

- [x] 6.1 Save when the editor closes; prove with `web/test/note-leave.test.ts` `closing_saves_one_version`, `text_typed_during_a_save_is_saved_too`, `an_unchanged_note_makes_no_version`, `someone_elses_change_is_kept`, `a_refused_save_keeps_the_draft`, `an_emptied_note_is_not_saved` and `a_discarded_draft_is_not_saved`.
- [x] 6.2 Save before the note's page, its preview or the window goes, and ask when that was refused; prove with `leaving_the_page_saves`, `closing_the_preview_saves`, `a_refused_save_asks_before_the_text_goes`, `closing_the_window_saves_or_asks`, `a_host_that_does_not_wait_keeps_the_window` and `reloading_asks_while_text_is_unsaved`.
- [x] 6.3 Save when the app or tab goes to the background; prove with `going_to_the_background_saves` and `coming_back_continues_from_the_saved_version`.
- [x] 6.4 Amend `files-note-save-in-place` and the guides `docs/offline-directions.md` and `docs/files-previews.md`.
- [ ] 6.5 Check it in Hub on the iPhone simulator and record the result.

## 10. One page to read and write (scope `files`)

Requires: notes-daily-use group 5, notes-daily-use group 6

Groups 10 and 12 go live together, because tables, pictures and quotes look finished today.

- [x] 10.1 Keep every byte; prove with `web/test/note-bytes.test.ts` `opening_and_moving_changes_nothing`, `typing_and_undoing_gives_the_same_bytes` and `a_change_leaves_every_other_byte` for a set of awkward notes.
- [x] 10.2 Read links and tags as the server does, and stay quick with hostile text; prove with `web/test/note-grammar.test.ts` `links_and_tags_are_those_the_server_reads`, `a_hostile_paragraph_does_not_hold_the_page_up` and `a_link_poses_when_its_words_are_another_address`.
- [x] 10.3 Write in the finished text in Notes; prove in Chromium with `web/tests/browser/note-write.test.ts` `a_note_is_a_page`, `signs_show_only_where_the_cursor_is`, `a_press_puts_the_cursor_where_it_was_made`, `looking_around_saves_nothing`, `a_box_is_ticked_with_the_mouse_and_the_keyboard`, `enter_goes_on_with_a_list_and_ends_it`, `a_link_opens_beside_the_cursor_or_with_a_key`, `words_that_name_another_address_show_the_real_one`, `nothing_in_a_note_runs_or_loads` and `typing_in_a_long_note_stays_quick`, and with the tests of the Notes window for denied access.
- [x] 10.4 Use the same editor behind **Edit note** in Files; prove with `web/test/note-page.test.ts`, `web/test/note-save.test.ts`, `web/test/note-leave.test.ts`, `web/test/upload-window.test.ts` and, by touch and without a connection, with `files-link.test.ts` in the page of Hub.

## 11. Move in and out (scope `files`)

- [x] 11.1 Upload a synthetic export with folders, pictures, spaces and umlauts in names and old dates, list it, and take it out as a ZIP; prove with `server/crates/stube/tests/files_notes.rs` `an_export_comes_in_and_goes_out_unchanged` and `without_access_nothing_moves`. Fix what the test finds.
- [x] 11.2 Write a guide for moving notes in and out, with the offline table of design D8, and add it to `website/guides.mjs`. Prove it by following it on the web with the synthetic export (`notes-in-and-out-live.test.ts`).
- [x] 11.3 Offer **Download ZIP** below **Export folder…** in browsers with a folder picker, because only the ZIP keeps the dates; prove with `folder-download.test.ts` `browsers_with_a_folder_picker_offer_the_export_first_and_the_zip_below`.
- [x] 11.4 A repeated folder upload skips files that are there: same folder, same name, same bytes, and the person may see the file. `POST /files` and `files_write` take `skip_same`; the window asks with name and hash before it sends bytes. Prove with `server/crates/stube-files/tests/skip_same.rs`, `files_notes.rs` `an_upload_that_stopped_halfway_ends_with_every_file_once` and `upload.test.ts` `sends_only_what_is_missing_and_says_so_once`.
- [x] 11.5 Read an earlier text of a note before bringing it back. The server needs one route and one MCP tool that return the text of a version, for the people who are shown it in the list of versions, and `404` for everybody else.

## 12. The rest of the page (scope `files`)

Requires: notes-daily-use group 10

- [x] 12.1 Tables, pictures and quotes look finished; prove with `note-write.test.ts` `a_table_is_a_table_while_one_writes_in_it`, `an_empty_cell_keeps_its_column`, `a_cell_keeps_its_edges`, `a_quote_has_no_signs` and `tables_pictures_and_quotes_belong_to_the_page`, which also finds no address from the internet.
- [x] 12.2 A `/` menu and a bar on a selection, at the bottom on a touch screen; prove with `the_menu_inserts_what_is_chosen` and `a_bar_styles_the_selection_and_undo_takes_it_back`, both with an axe check, and with `a_finger_ticks_the_box_it_is_on` in the page of Hub.
- [x] 12.3 One title; prove with `the_file_name_is_a_title_that_is_not_in_the_text`, `the_file_name_gives_way_without_moving_the_cursor`, `the_title_is_in_the_header_once_it_is_scrolled_away`, and `web/test/notes-rename.test.ts` `the_title_is_offered_as_the_name` and `a_reader_is_offered_no_name`.

## 13. Saving while writing (scope `files`)

Requires: notes-daily-use group 12

Goes live together with groups 14 and 15.

- [x] 13.1 Save after a pause and at least every 30 seconds, one save at a time, for the version that was read. Measure versions and storage for an hour of writing first and choose the pause with them. Amend D7.
- [x] 13.2 Show "Saved", "Saving…" and "Not saved: no connection"; the text stays in the window and is tried again (`notes-saving.test.ts`). Keeping it on the device is #2659.
- [x] 13.3 Write in the page of a Markdown file in Files, without a dialog; prove with `note-page.test.ts` `what_is_typed_is_saved_in_the_file`, `the_same_line_changed_twice_goes_on_in_a_file_of_its_own`, `access_that_ended_while_writing_keeps_the_text` and `the_save_dialog_of_the_app_comes_after_the_save`, with `note-no-editor.test.ts`, and in the page of Hub with `files-note.test.ts`. Amend D6, D7 and D10.
- [x] 13.4 After a refusal for lack of space, try again as without an answer, and never after a lost right; prove with `notes-saving.test.ts` `without_space_writing_on_tries_again`, `space_that_is_free_later_is_found_without_writing`, `without_space_for_a_separate_file_there_is_one_in_the_end` and `a_refusal_is_said_once_and_not_repeated`.
- [x] 13.5 Retry the same save with its `Idempotency-Key` after a gateway `409` `urn:stube:problem:conflict`; `502`/`408` proxy replies already kept their keys, and an ambiguous keyed reply is marked `unanswered` for the next layer, while an upload that failed before any keyed write is not; prove with `notes-save-replies.test.ts` `a_gateway_conflict_keeps_the_key_for_the_same_text`, `a_gateway_conflict_on_a_new_note_keeps_the_key`, `another_409_is_a_refusal`, `a_plain_proxy_502_replays_a_replace`, `a_plain_proxy_408_replays_a_replace`, `a_plain_proxy_502_replays_a_new_note`, `a_plain_proxy_408_replays_a_new_note` and `an_upload_that_fails_before_a_keyed_write_is_not_unanswered`. No D8 change.
- [x] 13.6 Continue newer text after a lost reply: settle the exact unanswered save first with the same key, payload and target (including new notes, another person's lines, a real conflict and a lost reconcile), keep the confirmed base through 503, no space, an offline upload and a pane that moved on; prove with `notes-retry.test.ts` `a_successful_save_does_not_keep_its_base`, `a_queued_new_note_joins_their_other_line`, `a_queued_new_note_without_a_version_reconciles`, `leaving_a_new_note_while_it_joins_keeps_both_lines`, `leaving_a_new_note_without_a_version_reconciles`, `staying_in_a_new_note_after_a_held_join`, `staying_in_a_new_note_after_a_lost_join`, `typing_while_a_new_note_join_is_on_its_way`, `an_unknown_version_never_sends_an_empty_etag`, `typing_on_their_line_while_a_new_note_join_is_on_its_way_staying_keeps_both`, `typing_on_their_line_while_a_new_note_join_is_on_its_way_staying_after_a_failed_try_keeps_both`, `typing_on_their_line_while_a_new_note_join_is_on_its_way_leaving_keeps_both`, `typing_on_their_line_while_an_existing_join_is_on_its_way_keeps_both`, `a_queued_save_keeps_the_line_the_first_joined`, `a_lost_reconcile_that_joined_their_line_keeps_it`, `a_replayed_join_is_shown_before_more_typing`, `leaving_while_a_save_joins_keeps_both_lines`, `joins_another_persons_line`, `keeps_both_when_the_same_line_conflicts`, `another_editor_does_not_settle_a_lost_reply`, `keeps_the_base_through_503_and_no_space`, `keeps_a_new_note_through_no_space`, `joins_a_new_note_that_somebody_else_changed`, `reconciles_after_a_lost_reply_without_a_version`, `replays_a_lost_reconcile_reply_before_newer_text`, `does_not_send_text_offline_after_a_replay` and `a_newer_pane_base_drops_the_old_attempt`. No D8 change.
- [x] 13.7 Drop unanswered and confirmed retry state on discard, including delayed failures, and keep a later conflict's own copy; prove with `notes-retry.test.ts` `discarding_clears_an_unanswered_save`, `discarding_clears_a_delayed_unanswered_save` and `a_later_conflict_keeps_its_new_copy`. No D8 change.
- [x] 13.8 Finish pending saves: continue saving in a conflict copy changed before its version is read, reconcile newer text at once after a lost reply whose version cannot be read yet (including when switching away), keep both on conflict, drop on discard and keep the text after denial; prove with `notes-retry.test.ts` `keeps_saving_in_a_copy_changed_before_its_version_is_read`, `joins_a_new_note_that_somebody_else_changed`, `switching_away_after_a_lost_reply_joins_newer_text`, `switching_away_after_a_lost_reply_keeps_both_on_conflict`, `discarding_clears_a_reconcile_after_a_lost_reply` and `a_refused_reconcile_after_a_lost_reply_keeps_the_text`. No D8 change.
- [x] 13.9 Keep a tick with the page while a save moves it to a copy or a newer version loads, instead of writing the original or losing the tick; prove with `notes-retry.test.ts` `keeps_a_pending_tick_when_a_conflict_copy_arrives_unknown`, `keeps_a_pending_tick_when_a_conflict_copy_arrives_known`, `keeps_typing_after_a_pending_tick_moves_to_a_copy_unknown`, `keeps_typing_after_a_pending_tick_moves_to_a_copy_known`, `keeps_a_pending_tick_when_closing_into_a_copy_unknown`, `keeps_a_pending_tick_when_closing_into_a_copy_known`, `keeps_a_tick_made_during_an_ordinary_save_when_text_returns`, `keeps_a_tick_made_while_a_newer_version_loads_close` and `shows_newer_version_after_tick_and_untick_during_load`. No D8 change.
- [x] 13.10 Keep typed text over the version it was written against while a tick saves over someone else's change, joining both or keeping a conflict copy; prove with `notes-tick-overwrite.test.ts` `keeps_their_change_when_typing_after_a_skipped_read`, `keeps_their_change_when_typing_after_a_tick_is_saved`, `keeps_their_change_when_closing_after_a_tick_and_typing` and `keeps_both_when_their_change_and_typing_after_a_tick_conflict`. No D8 change.
- [x] 13.11 Keep the saved tick in the base text while own text is apart, so unticks and a reworded tick line join without a copy or a box that ticks itself again, and resume autosave after an undone typing when a delayed tick read moves the ticks; prove with `notes-tick-timing.test.ts` `ticked_then_typed_then_unticked_stays_unticked_with_their_text`, `ticked_then_same_line_reworded_joins_without_a_copy`, `ticked_typed_unticked_then_closed_stays_unticked_with_their_text` and `notes-tick-undo.test.ts` `shows_saved_newer_text_after_undoing_typing_while_a_tick_reads_it`. No D8 change.
- [x] 13.12 Stop a refused tick from saving typed text by itself: carry structured failure kinds from ticks, show Not saved once and keep the draft until Save note or leaving for 403/404, preserve tick-only rollback and offline/507 auto-retry, stop a pending tick flush in autosave from falling through to a typed write, keep typed text when the pane is destroyed during a pending tick or quiet keep, keep each pane's note id stable after it is gone, suppress a redundant tick toast while the typed text's save reports, skip a stale typed write after tick renewal (failed, or successful with another edit) and clear a held draft once the ready editor returns to the saved text without dropping running, lost or confirmed-unknown saves (including unknown copy); prove with `notes-tick-refusal.test.ts` `refused_tick_*_stops_without_extra_writes` (403 and 404, early and late, other and alone, kept and undone), `save_note_retries_once_and_joins_their_text_after_refusal_*`, `leaving_retries_once_and_joins_their_text_after_refusal_*`, `tick_only_rolls_back_without_not_saved_*`, `retries_space_refusal_by_itself_and_saves`, `retries_connection_refusal_by_itself_and_saves`, `destroy_*_after_a_refused_tick_saves_typed_text_and_joins_theirs`, `destroy_*_under_denial_keeps_the_draft_and_says_unsaved`, `destroy_*_without_an_answer_recovers_once_without_a_duplicate`, `destroy_while_a_quiet_keep_saves_preserves_latest_typing_*`, `leaving_garden_keeps_backpack_tick_waiting_until_it_saves`, `closing_after_switching_back_waits_for_the_other_notes_tick`, `quick_return_shows_the_other_notes_saved_tick`, `switch_saves_typed_text_with_tick_without_false_tick_toast_*`, `switch_persistent_denial_gives_one_named_warning`, `v4b_lost_read_after_412_saves_typed_text_by_itself`, `v5_keeps_changing_during_the_tick_saves_typed_text_by_itself`, `v6_successful_tick_clears_old_refusal_for_later_typing`, `v7_typed_and_taken_back_with_a_refused_tick_uses_the_tick_toast`, `failed_tick_renewal_does_not_save_old_typed_text_after_revert_*`, `successful_tick_renewal_keeps_other_edit_after_undo_*`, `undoing_refused_edit_*_keeps_saved_text_on_*`, `typing_after_undoing_refused_edit_saves_only_the_new_text`, `lost_answer_after_landing_then_undo_and_retype_saves_one_text`, `opening_and_leaving_before_ready_keeps_the_refused_draft`, `refused_new_note_reload_*`, and `notes-retry.test.ts` `release_keeps_*` and `release_forgets_a_new_files_known_version_draft`. No D8 change.

- [x] 13.13 Let text taken back while a plain save is on its way end as taken back: stop the running save from hiding the undo, write the undo once after it, warn once and drop a refused undo, keep the server file visible after a refused undo while staying, preserve a queued newer save, and never save an empty page while it opens; prove with `notes-undo-unsettled.test.ts` `undo_in_flight_leave_writes_undo_once`, `undo_in_flight_after_refused_first_save_*`, `undo_after_first_save_finishes_writes_undo`, `undo_after_leaving_when_first_save_succeeds_and_undo_refused_*`, `undo_after_staying_when_first_save_succeeds_and_undo_refused_*`, `queued_newer_save_survives_refused_undo_*`, `typing_during_refused_undo_reload_survives_*`, `lost_undo_with_same_line_change_makes_no_copy_*`, `reopen_leave_before_ready_never_writes_empty`, `control_no_undo_in_flight_leave_writes_today`, `control_undo_then_retype_in_flight_leave_writes_today`, `queued_undo_same_line_conflict_warns_once_and_shows_theirs`, and `notes-retry.test.ts` `unsettled_reports_running_and_settled_text`, `a_saved_new_note_joins_their_other_line_after_more_typing`. No D8 change.

- [x] 13.14 Let text taken back after an unanswered plain save end as taken back: send the unanswered save again with its own key before the undo, make no copy for an undo that did not land, keep other people's changes, retry an undo without an answer or space, warn once and drop a refused undo, make a window close wait for `saveAll()` to save the newest text, returning false and keeping the newest text for the close warning when `saveAll()` returns false without discarding it or retrying it inside `saveAll()`, leave ordinary pane refusal handling distinct, and avoid loading or saving an empty note while the text is unsettled. Prove with `notes-undo-lost.test.ts` `lost_after_landing_undo_*` (including `close_reopen`), `lost_before_landing_undo_*`, `lost_before_landing_undo_reopen_never_shows_withdrawn_text`, `lost_after_landing_undo_keeps_other_line_edit`, `refused_undo_*`, `undo_own_lost_answer_after_replay_*`, `undo_after_replay_full_507_*`, `undo_upload_fails_before_put_after_replay_keeps_unsettled_and_retries`, `lost_undo_does_not_flip_when_their_change_arrives_in_the_list`, `lost_undo_then_tick_saves_tick_and_drops_removed_text`, `lost_reopen_leave_before_ready_never_writes_empty`, `note-page-undo-unsettled.test.ts` `files_page_closing_and_unload_wait_for_an_unsettled_undo`, `notes-retry.test.ts` `unsettled_reports_a_lost_save`, `undo_replay_after_a_lost_save_412_makes_no_copy`, `save_all_replays_lost_save_then_saves_undo`, `save_all_keeps_undo_after_an_unanswered_undo`, `notes-kept-typing.test.ts` `a_text_is_deleted_only_when_the_server_took_what_the_page_shows`, `a_second_release_after_a_stale_save_keeps_the_newest_text`, `notes-app.test.ts` `a_failed_save_keeps_the_text` for retained text and a blocked close, and existing `clears_old_ticks_when_switching_to_a_changed_copy` for a copy already made before the undo remains. No D8 change.

## 14. Versions as sittings (scope `files`)

Requires: notes-daily-use group 13

Decided by the user on 29 December 2026: every save stays a version for ever. Nothing is merged or deleted.

- [x] 14.1 Show the saves of one person with less than about 30 minutes between them as one line that opens to the single saves, with right times and counts across pages.

## 15. Two people in one note (scope `files`)

Requires: notes-daily-use group 13

- [x] 15.1 Join the changes of two people line by line, save the joined text for the newest version, and keep both texts where the same block changed: `note-join.test.ts`, `notes-together.test.ts`. After a conflict there is one copy, and typing goes on in it.
