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

- [x] 2.1 Offer **Edit note** on the note's page to people who may edit; prove with `web/test/note-page.test.ts` `edit_starts_from_the_note_and_shows_the_saved_text` and `a_viewer_gets_no_edit`.
- [x] 2.2 Edit a note whose folder is hidden; prove with `a_note_shared_alone_is_saved_in_place` and `a_conflict_without_a_folder_keeps_the_draft`.
- [x] 2.3 Offer **Share** with the shared panel; prove with `share_opens_the_sharing_panel_for_the_note` and `without_the_right_to_share_there_is_no_button`.

## 5. Tick a checkbox (scope `files`)

Requires: notes-daily-use group 2

- [ ] 5.1 Change one sign in the source; prove with `web/test/note-tick.test.ts` `only_the_sign_changes`, `line_endings_stay` and `a_checkbox_in_a_code_block_is_none`.
- [ ] 5.2 Save it for the version that was read; prove with `a_tick_is_saved_in_place`, `a_line_added_meanwhile_stays`, `a_line_that_is_gone_writes_nothing`, `quick_ticks_make_one_version`, `a_lost_answer_makes_no_second_version`, `a_viewer_cannot_tick` and `without_access_the_tick_goes_back`.
- [ ] 5.3 Try it with two sessions and the assistant path on one household; prove with `server/crates/stube/tests/files_notes.rs` `a_tick_and_files_replace_keep_each_others_change`.

## 6. Leaving saves an existing note (scope `files`)

Requires: notes-daily-use group 2

Built directly after group 2, because editing from the note's page made it easier to lose text.

- [x] 6.1 Save when the editor closes; prove with `web/test/note-leave.test.ts` `closing_saves_one_version`, `text_typed_during_a_save_is_saved_too`, `an_unchanged_note_makes_no_version`, `someone_elses_change_is_kept`, `a_refused_save_keeps_the_draft`, `an_emptied_note_is_not_saved` and `a_discarded_draft_is_not_saved`.
- [x] 6.2 Save before the note's page, its preview or the window goes, and ask when that was refused; prove with `leaving_the_page_saves`, `closing_the_preview_saves`, `a_refused_save_asks_before_the_text_goes`, `closing_the_window_saves_or_asks`, `a_host_that_does_not_wait_keeps_the_window` and `reloading_asks_while_text_is_unsaved`.
- [x] 6.3 Save when the app or tab goes to the background; prove with `going_to_the_background_saves` and `coming_back_continues_from_the_saved_version`.
- [x] 6.4 Amend `files-note-save-in-place` and the guides `docs/offline-directions.md` and `docs/files-previews.md`.
- [ ] 6.5 Check it in Hub on the iPhone simulator and record the result.

## 10. Help with writing (scope `files`)

Requires: notes-daily-use group 1

- [ ] 10.1 The buttons, lists on Enter and **Read**; prove with `web/test/note-write.test.ts` `each_button_changes_only_the_selected_lines`, `enter_continues_and_ends_a_list`, `undo_takes_back_one_step`, `reading_and_back_keeps_the_text_and_cursor` and an axe check.

## 11. Move in and out (scope `files`)

- [ ] 11.1 Upload a synthetic export with folders, pictures, spaces and umlauts in names and old dates, list it, and take it out as a ZIP; prove with `server/crates/stube/tests/files_notes.rs` `an_export_comes_in_and_goes_out_unchanged` and `without_access_nothing_moves`. Fix what the test finds.
- [ ] 11.2 Write a guide for moving notes in and out, with the offline table of design D8, and add it to `website/guides.mjs`. Prove it by following it on the web with the synthetic export.
