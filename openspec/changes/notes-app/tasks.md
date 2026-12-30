# Tasks

Each group is one pull request of about 500 changed lines or less, without tests and generated files. Each task names the test that fails first.

## 1. A module can offer a second app (scope `sdk`)

Unblocks the Notes icon on the desktop and in Hub.

- [x] 1.1 The field `ClientSurface.apps: Vec<AppEntry>`, its builder `ClientSurface::app` and its checks; prove with `server/crates/stube-sdk/src/surface.rs` `an_app_with_a_taken_id_is_refused`, `an_app_route_outside_its_id_is_refused` and `an_unknown_app_icon_is_refused`.
- [x] 1.2 List apps in the UI manifest and in the default dock; prove with `server/crates/stube-web/tests/ui_manifest.rs` `an_app_is_listed_with_its_owners_bundle`, `an_app_leaves_with_its_owner` and `an_app_needs_its_owners_scope`.
- [x] 1.3 Raise the module contract and update the skills `stube-module` and `stube-core-extension`.

## 2. Notebooks (scope `files`)

A person can make, list and remove notebooks through REST and an assistant.

Requires: notes-app group 1

- [x] 2.1 The table and its services; prove with `server/crates/stube/tests/files_notebooks.rs` `a_folder_becomes_a_notebook_and_back`, `a_new_notebook_is_private`, `a_viewer_cannot_mark_a_folder` and `a_repeated_request_makes_one_notebook` and `listing_makes_nothing`.
- [x] 2.2 Access; prove with `another_member_sees_only_the_shared_notebook`, `revoked_access_removes_the_notebook` and `a_link_has_no_notebooks_and_a_path_from_what_is_shared`.
- [x] 2.3 The flat list of notes; prove with `notes_are_listed_with_their_folders`, `dot_folders_are_left_out`, `the_list_is_what_each_item_answers` (a deeper note with its own share, one trashed before the share, one below a trashed folder, a nested notebook), `a_notebook_in_a_trashed_folder_is_not_listed`, `an_unchanged_list_is_not_sent_again`, `without_access_the_list_is_not_found` and `notebooks_rest_mcp_parity`.

## 3. Notes on the desktop (scope `files`)

A person opens Notes from its own icon, reads and edits a note beside the folders, and opens any note by name.

Requires: notes-app group 2

- [x] 3.1 The app and its first notebook; prove with `web/test/notes-app.test.ts` `the_first_visit_makes_one_notebook`, `folders_and_note_are_side_by_side`, `a_phone_shows_one_at_a_time`, `losing_access_clears_the_window` and an axe check.
- [x] 3.2 Open a note by name with Mod+O; prove with `open_note_finds_by_name_and_folder` and `open_note_works_with_the_keyboard`.
- [x] 3.3 Edit beside the folders, saved in place and on leaving; prove with `leaving_a_note_saves_it`, `someone_elses_change_is_kept` and `a_viewer_gets_no_edit`.
- [x] 3.4 Measure a notebook of 10,000 notes and record the times here. In 200 folders, with a debug build on a busy machine: the whole list (6 pages, 2.2 MB before compression) 4.0 s the first time and 1.3 to 1.5 s after that; a page with one entry 0.12 s. In Node: folders 12 ms, all rows 20 ms, finding a name 32 ms.

## 4. A new note and more notebooks (scope `files`)

Requires: notes-app group 3

- [x] 4.1 New note named by its first line; prove with `web/test/notes-new.test.ts` `the_first_line_names_the_note`, `signs_and_forbidden_characters_are_left_out`, `an_empty_note_leaves_nothing`, `a_retry_makes_no_second_note` and `a_refused_create_keeps_the_text`.
- [x] 4.2 New notebook, an existing folder as notebook, share and remove; prove with `a_folder_can_be_chosen`, `sharing_opens_the_panel_for_the_folder` and `removing_keeps_the_files`.
- [x] 4.3 A user guide `docs/notes.md` with pictures, listed in `website/guides.mjs`.

## 5. Links between notes (scope `files`)

Requires: notes-app group 3

- [x] 5.1 Read links in the shared Markdown reader; prove with `web/test/note-links.test.ts` over `web/test/note-marks.json`, and `a_link_in_code_stays_text`.
- [x] 5.2 Follow a link, also to a heading and to a note that is not there yet; prove with `a_link_opens_the_note`, `hidden_and_missing_look_the_same` and `a_missing_note_can_be_made`.
- [x] 5.3 Suggestions after `[[`; prove with `suggestions_follow_typing`, `enter_puts_the_name_in` and `escape_keeps_the_text`.
- [x] 5.4 The same links in Files' own viewer, inside the notebook of the note or its folder; prove with `files_viewer_follows_a_link`.

## 6. Linked from (scope `files`)

Requires: notes-app group 5

Two pull requests: 6.1, then 6.2 with 6.3.

- [x] 6.1 The index and its job; prove with `server/crates/stube/tests/files_note_index.rs` `a_saved_note_is_indexed`, `a_late_event_changes_nothing`, `notes_from_before_are_indexed`, `a_deleted_note_leaves_no_rows` and the server's run over `note-marks.json`.
- [x] 6.2 Links of a note; prove with `linked_from_names_only_visible_notes`, `a_hidden_note_of_the_same_name_is_not_told`, `links_are_what_each_note_answers` (with a note trashed before the share and one below a trashed folder), `without_access_links_are_not_found` and `links_rest_mcp_parity`.
- [x] 6.3 The list under the note; prove with `web/test/notes-links.test.ts` `linked_from_opens_the_other_note` and `an_empty_list_takes_no_room`.

## 7. Tags, pictures and today (scope `files`)

Requires: notes-app group 6

- [x] 7.1 Tags; prove with `tags_count_only_visible_notes`, `tags_are_what_each_note_answers` (with the same two), `without_access_tags_are_not_found`, `tags_rest_mcp_parity` and `web/test/notes-tags.test.ts` `a_tag_lists_its_notes`.
- [x] 7.2 Pictures by name and by relative address; prove with `web/test/note-pictures.test.ts` `a_picture_is_shown_when_in_view`, `hidden_and_missing_look_the_same` and `nothing_is_loaded_from_the_internet`.
- [x] 7.2a Add pictures by paste, drop and chooser; prove with `web/test/note-add-pictures.test.ts` `the_link_is_saved_only_when_the_picture_is_there`, `no_file_is_written_over`, `a_failed_upload_says_so_there_and_can_be_tried_again`, `a_note_that_was_left_gets_its_picture_too`, `a_change_made_meanwhile_stays_in_a_note_that_was_left`, `a_person_who_may_only_view_has_no_such_action` and `a_photo_from_an_iphone_shows_as_the_server_made_it`, with `web/tests/browser/note-add-pictures.test.ts`, and in the page of Hub with `e2e/notes.test.ts` `a_chosen_picture_comes_into_the_note`.
- [x] 7.3 The note for today; prove with `web/test/notes-today.test.ts` `today_opens_or_starts_one_note` and `the_local_date_counts`.

## 8. Rename keeps links (scope `files`)

Requires: notes-app group 6

- [x] 8.1 The rename and the links in one request; prove with `server/crates/stube/tests/files_note_rename.rs` `links_follow_a_rename`, `only_the_name_changes`, `a_note_of_the_same_name_keeps_its_links`, `notes_i_may_only_view_stay`, `notes_in_the_trash_stay`, `a_person_who_sees_only_a_part_renames_only_the_file`, `a_note_in_no_notebook_is_renamed_alone`, `a_note_saved_before_the_write_stays`, `an_assistant_asks_before_a_rename`, `a_change_meanwhile_is_kept`, `a_repeated_rename_changes_nothing` and `rename_rest_mcp_parity`.
- [x] 8.2 Rename in Notes, with the question when notes of others change; prove with `web/test/notes-rename.test.ts` `the_question_says_how_many` and `a_person_who_sees_only_a_part_is_told`.
- [x] 8.3 A rename that could not finish in time is refused before it changes anything, and only the note can be renamed instead; prove with `files_note_rename.rs` `too_many_links_are_refused_before_anything_changes` and `a_rename_that_is_cut_off_changes_nothing`, and with `web/test/notes-rename.test.ts` `too_many_links_offer_to_rename_only_the_note` and `too_many_links_are_told_before_the_count_is_there`.

## 8a. A move keeps links (scope `files`)

Requires: notes-app group 8

- [x] 8a.1 Read ordinary links to notes, keep them in the index and change them in a rename; prove with `server/crates/stube/tests/files_note_rename.rs` `ordinary_links_follow_a_rename`, `an_address_in_another_folder_stays`, `ordinary_links_in_notes_i_may_only_view_stay` and `notes_read_by_older_rules_are_read_again`, and the unit tests of `note_marks.rs` `an_address_says_where_it_stands`.
- [x] 8a.2 The move and the links in one request; prove with `server/crates/stube/tests/files_note_move.rs` `links_with_a_folder_follow_a_move`, `a_link_that_would_lead_elsewhere_gets_its_folder`, `the_moved_note_takes_no_links_of_another`, `the_moved_note_keeps_its_own_links_and_pictures`, `a_link_without_a_folder_to_name_is_named_before`, `a_move_to_another_notebook_is_refused`, `a_person_who_sees_only_a_part_moves_only_the_file`, `notes_i_may_only_view_are_named_and_stay`, `too_many_links_are_refused_before_anything_changes`, `a_repeated_move_changes_nothing`, `a_move_is_denied_without_access` and `move_rest_mcp_parity`.
- [x] 8a.3 Undo in one request; prove with `files_note_move.rs` `undo_puts_every_text_back`, `undo_keeps_a_change_made_meanwhile`, `undo_changes_no_note_i_may_not_edit`, `undo_takes_back_nothing_but_links`, `undo_puts_no_older_text_back_when_a_save_is_hidden` and `undo_to_a_taken_name_changes_nothing`.
- [x] 8a.4 Move in Notes with the question and Undo, and the guide, which also says that a move in Files changes no links; prove with `web/test/notes-move.test.ts` `the_question_names_the_notes_that_stay`, `a_moved_note_comes_back_with_undo`, `only_folders_of_the_notebook_are_offered` and `who_may_only_view_cannot_move`, and in the page of Hub with `e2e/notes.test.ts` `a_note_moves_in_hub`.

## 8b. Open ordinary links (scope `files`)

Requires: notes-app group 8

- [x] 8b.1 Open `[the recipe](../Recipes/Bread.md#Oven)` while reading and writing, in Notes and in Files, a file that is no note in Files, and nothing outside the notebook; prove with `web/test/note-paths.test.ts` `an_address_opens_its_note`, `a_link_goes_to_its_heading`, `another_file_opens_in_files`, `what_does_not_open_says_so`, `hidden_and_missing_take_the_same_steps` and `typed_text_is_saved_before_the_page_changes`, and `web/test/note-follow.test.ts` `an_ordinary_link_stays_in_the_notebook_or_the_folder`, and `server/crates/stube-files/tests/folders.rs` `a_hidden_name_is_answered_like_one_that_is_not_there`.

## 8c. Search in the text (scope `files`)

Requires: notes-app group 3

- [x] 8c.1 Find a note by words of its text in **Open a note** (D3a); prove with `web/test/notes-search.test.ts` `text_matches_follow_the_names`, `typing_on_asks_once`, `the_arrows_go_through_both_parts`, `a_late_answer_never_replaces_a_newer_one`, `a_failed_search_leaves_the_names`, `it_says_when_only_the_best_are_shown` and `nothing_here_is_not_nothing_found_when_there_may_be_more`, `server/crates/stube/tests/files_notebooks.rs` `the_text_of_a_private_notebook_leaves_no_trace_in_a_search`, and with two people on the desktop and in the page of Hub with `e2e/notes-live.test.ts`.

## 9. Notes in Hub (scope `app-files`)

Requires: notes-app group 4

- [x] 9.1 Notes as a destination and on Home; prove with `clients/apps/general/test/files_tab_test.dart` `notes_opens_inside_hub` and `clients/apps/general/test/home_test.dart` `without_files_there_is_no_notes` and `an_older_server_shows_no_notes`.
- [x] 9.2 The keyboard, Back and the layout on a phone; prove with `clients/packages/stube_module/web/e2e/notes.test.ts` `back_goes_from_the_note_to_the_list`.
- [x] 9.3 Update `docs/general-modules.md` with its picture and run `make check-dart-visuals`.

- [x] 9.4 Delete a note and undo it; prove with `web/test/notes-delete.test.ts` `a_deleted_note_comes_back_with_undo`, `text_typed_last_is_saved_before`, `text_that_cannot_be_saved_keeps_the_note`, `a_refusal_is_told_and_the_note_stays` and `who_may_only_view_cannot_delete`, and in the page of Hub with `e2e/notes.test.ts` `a_deleted_note_comes_back_in_hub`.

- [x] 9.5 See and restore the versions of a note in Notes, with the list of Files; prove with `web/test/notes-versions.test.ts` `an_earlier_text_comes_back_to_the_page`, `text_typed_last_is_a_version_too`, `text_that_cannot_be_saved_keeps_the_list_closed`, `a_change_made_meanwhile_is_kept` and `without_access_to_the_history_it_says_so`, and in the page of Hub with `e2e/notes.test.ts` `an_earlier_version_comes_back_in_hub`.

## 10. Proof

- [x] 10.1 Move an existing folder of linked notes in, make it a notebook, follow links, share one of two notebooks and take the folder out unchanged; prove with `server/crates/stube/tests/files_notebooks.rs` `a_notebook_comes_in_and_goes_out_unchanged` and a cross-client run recorded in #2477.
- [ ] 10.2 Run the focused local checks and the `verify` skill; every required CI check passes.
