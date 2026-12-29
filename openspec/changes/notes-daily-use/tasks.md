# Tasks

Each group is one pull request under about 500 changed lines, in this order of value. Each task names the test that fails first. Groups 1, 3 and 11 do not depend on each other.

## 1. Read a note formatted (scope `files`)

A member reads a recipe or a list as it is meant to look, on the web and in Hub.

- [x] 1.1 Turn the parsed text into fixed elements; prove with `web/test/note-view.test.ts` `headings_lists_checkboxes_and_tables_are_shown`, `html_in_a_note_is_text`, `a_script_link_is_text`, `a_picture_from_the_internet_is_a_link`, `deep_nesting_falls_back_to_the_source` and `properties_at_the_top_are_plain_text`.
- [x] 1.2 Show it in the viewer for members, with **Source**; prove with `a_note_opens_formatted_and_shows_its_source`, `without_access_nothing_is_shown`, `a_guest_sees_the_source`, an axe check, and in Chromium with the real bundle under the host's policy `clients/packages/stube_module/web/e2e/files-note.test.ts` `a_harmful_note_runs_and_loads_nothing`, `nothing_in_a_note_looks_like_a_control_of_stube` and `a_huge_note_does_not_hold_up_the_window`.
- [x] 1.3 Check that a link opens outside Hub's page; prove with `files-note.test.ts` `a_link_in_a_note_leaves_the_page_alone`.
- [x] 1.4 Record the size the parser adds, amend `files`, update `docs/files-previews.md` with a new picture and run the `verify` skill.

## 2. Edit and share from the note (scope `files`)

Requires: notes-daily-use group 1

- [ ] 2.1 Offer **Edit note** on the note's page to people who may edit; prove with `web/test/note-page.test.ts` `edit_starts_from_the_note_and_shows_the_saved_text` and `a_viewer_gets_no_edit`.
- [ ] 2.2 Edit a note whose folder is hidden; prove with `a_note_shared_alone_is_saved_in_place` and `a_conflict_without_a_folder_keeps_the_draft`.
- [ ] 2.3 Offer **Share** with the shared panel; prove with `share_opens_the_sharing_panel_for_the_note` and `without_the_right_to_share_there_is_no_button`.

## 3. All notes in one place (scope `files`)

A member finds a note without knowing its folder, on the web, in Hub's Files and through an assistant.

- [ ] 3.1 The `media` value `text/markdown` for managed notes and the next document version; prove with `server/crates/stube/tests/search.rs` `notes_are_listed_newest_first`, `media_text_still_finds_notes`, `another_members_private_note_is_not_listed`, `a_note_taken_back_leaves_the_list`, `a_renamed_note_joins_and_leaves_the_list` and `notes_rest_mcp_parity`.
- [ ] 3.2 The place **Notes** at `/files/notes`, declared in the module's routes, with paging, empty and failed states; prove with `web/test/notes.test.ts` `lists_notes_with_their_place`, `a_note_just_saved_is_first_at_once`, `more_loads_the_next_page`, `a_failed_list_can_be_retried` and an axe check.
- [ ] 3.3 Update the guide and the `stube-module` skill's note about Files search values. Run the `verify` skill.

## 4. A new note in one step (scope `files`)

Requires: notes-daily-use group 3

- [ ] 4.1 The name from the first line; prove with `web/test/new-note.test.ts` `the_first_line_names_the_note`, `signs_and_forbidden_characters_are_left_out` and `an_empty_first_line_gives_a_dated_name`.
- [ ] 4.2 New note in Notes, its folder and who can see it; prove with `a_new_note_goes_to_notes_in_home`, `the_folder_is_made_once`, `another_folder_can_be_chosen`, `a_retry_makes_no_second_note` and `a_refused_create_keeps_the_text`.

## 5. Tick a checkbox (scope `files`)

Requires: notes-daily-use group 2

- [ ] 5.1 Change one sign in the source; prove with `web/test/note-tick.test.ts` `only_the_sign_changes`, `line_endings_stay` and `a_checkbox_in_a_code_block_is_none`.
- [ ] 5.2 Save it for the version that was read; prove with `a_tick_is_saved_in_place`, `a_line_added_meanwhile_stays`, `a_line_that_is_gone_writes_nothing`, `quick_ticks_make_one_version`, `a_lost_answer_makes_no_second_version`, `a_viewer_cannot_tick` and `without_access_the_tick_goes_back`.
- [ ] 5.3 Try it with two sessions and the assistant path on one household; prove with `server/crates/stube/tests/files_notes.rs` `a_tick_and_files_replace_keep_each_others_change`.

## 6. Leaving saves (scope `files`)

Requires: notes-daily-use group 4

- [ ] 6.1 Save when the editor closes; prove with `web/test/note-leave.test.ts` `closing_saves_one_version`, `an_unchanged_note_makes_no_version`, `an_empty_new_note_leaves_nothing`, `someone_elses_change_is_kept` and `a_refused_save_keeps_the_draft`.
- [ ] 6.2 Save when the app or tab goes to the background; prove with `going_to_the_background_saves` and `coming_back_continues_from_the_saved_version`. Check it in Hub on the iPhone simulator and record the result.
- [ ] 6.3 Amend `files-note-save-in-place` and the guide `docs/offline-directions.md`.

## 7. Search in notes (scope `files`)

Requires: notes-daily-use group 3

- [ ] 7.1 The search field in Notes; prove with `web/test/notes.test.ts` `typing_finds_notes_only`, `the_query_stays_in_the_address` and `an_empty_answer_says_nothing_about_hidden_notes`, and with `server/crates/stube/tests/search.rs` `a_word_in_a_pdf_is_not_a_note`.

## 8. Notes on Hub's Home (scope `app-files`)

Requires: notes-daily-use group 3

- [ ] 8.1 The tile and its way into Files; prove with `clients/apps/general/test/home_test.dart` `notes_opens_the_list_inside_hub`, `without_files_there_is_no_notes_tile` and `an_older_server_shows_no_notes_tile` (its routes lack `/files/notes`).
- [ ] 8.2 Update `docs/general-modules.md` and its picture and run `make check-dart-visuals`.

## 9. Pictures and links beside a note (scope `files`)

Requires: notes-daily-use group 1

- [ ] 9.1 Look up relative addresses; prove with `web/test/note-beside.test.ts` `a_picture_in_a_folder_beside_is_shown`, `a_link_opens_the_other_note`, `hidden_missing_and_too_high_look_the_same`, `encoded_names_are_found` and `pictures_load_when_in_view`.

## 10. Help with writing (scope `files`)

Requires: notes-daily-use group 1

- [ ] 10.1 The buttons, lists on Enter and **Read**; prove with `web/test/note-write.test.ts` `each_button_changes_only_the_selected_lines`, `enter_continues_and_ends_a_list`, `undo_takes_back_one_step`, `reading_and_back_keeps_the_text_and_cursor` and an axe check.

## 11. Move in and out (scope `files`)

- [ ] 11.1 Upload a synthetic export with folders, pictures, spaces and umlauts in names and old dates, list it, and take it out as a ZIP; prove with `server/crates/stube/tests/files_notes.rs` `an_export_comes_in_and_goes_out_unchanged` and `without_access_nothing_moves`. Fix what the test finds.
- [ ] 11.2 Write a guide for moving notes in and out, with the offline table of design D8, and add it to `website/guides.mjs`. Prove it by following it on the web with the synthetic export.
