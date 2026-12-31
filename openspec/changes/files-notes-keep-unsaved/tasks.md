The code starts after the follow-up to #3098 is on `main`, since both change how Notes saves.

## 1. Notes that exist (scope `files`)

- [x] 1.1 Keep records encrypted, for one person and one window, and find on the server what a text began from; prove in Chromium with `web/tests/browser/notes-kept.test.ts` `the_text_returns_once_its_window_is_gone`, `the_key_cannot_be_read_out_and_nothing_readable_lies_there`, `another_account_or_household_finds_nothing`, `a_guest_of_a_link_keeps_nothing`, `a_text_that_is_not_needed_is_deleted`, `a_change_right_after_a_write_is_kept_too`, `the_last_of_many_quick_changes_stays`, `another_window_keeps_its_text`, `a_window_that_closed_takes_no_text_again`, `signing_out_deletes_and_nothing_comes_after_it`, `a_session_that_ended_keeps_the_text_and_adds_none`, `a_text_moved_to_another_place_is_not_opened` and `refused_storage_is_told`, each of which also checks that nothing is logged, and with `web/test/notes-began.test.ts` `a_text_the_server_has_is_saved`, `an_unchanged_note_goes_on_from_its_version`, `a_changed_note_finds_the_text_it_began_from`, `a_text_that_a_save_joined_is_never_guessed`, `a_save_never_replaces_a_text_that_was_joined`, `without_the_history_both_texts_are_kept`, `a_gone_note_and_one_without_access_look_the_same` and `without_an_answer_it_is_asked_again`.
- [x] 1.2 Keep what is typed in a note that has a file, bring it back and save it, also when the note is not opened; prove in Chromium with `web/tests/browser/notes-kept-typing.test.ts` `only_unconfirmed_text_is_kept`, `an_attempt_is_kept_before_it_is_sent`, `newer_text_outlives_an_older_answer`, `a_joined_text_is_confirmed`, `a_refused_save_keeps_the_newest_text`, `text_that_is_taken_back_or_given_up_goes`, `an_undo_after_a_lost_answer_stays_with_the_attempt`, `text_typed_while_a_checkbox_is_refused_stays`, `no_text_the_server_has_is_kept`, `the_text_returns_and_saves`, `a_text_saves_although_its_note_is_not_opened`, `a_change_made_meanwhile_is_kept`, `two_texts_of_one_note_are_both_kept`, `an_unanswered_attempt_is_settled_first` and `without_storage_it_says_so`.
- [ ] 1.3 Prove on a real server with `e2e/notes-kept-live.test.ts`: reload and closed tab without a connection, two tabs, a change by another person, and another account in the same browser.
- [x] 1.4 Keep other pages out; prove with `e2e/stored-pages-live.test.ts` `a_stored_page_cannot_read_the_text_or_use_the_key`, which opens stored HTML, SVG and XML files with a script, and `a_stored_script_runs_neither_in_a_page_nor_as_a_worker`, and `server/crates/stube/tests/stored_pages.rs` `every_way_to_a_stored_file_is_sandboxed`, for files, versions, shared links and WebDAV.
- [x] 1.5 Give the writer their words when access ended or the note is gone: **Copy text** or **Save as a new note** in a notebook they choose, then delete them from the device. A save that is refused while the note is open offers a copy in the person's Home. Prove with `web/tests/browser/notes-kept-typing.test.ts` `without_access_the_words_can_be_saved`, `without_access_the_words_can_be_copied`, `a_copy_that_fails_and_later_keep_the_text` and `a_refused_save_can_go_to_a_note_of_ones_own`.

## 2. Signing out (scopes `ui`, `app-files`)

Requires: files-notes-keep-unsaved group 1

- [x] 2.1 Ask on the desktop, and in Settings under **Sign out everywhere**; prove with `web/shell/test/browser/sign-out-unsaved.test.ts` `signing_out_asks_and_deletes`, `it_says_how_many_and_no_title`, `save_first_opens_notes`, `cancel_has_the_focus_and_changes_nothing`, `another_persons_text_stays`, `a_sign_out_that_fails_keeps_the_text` and `an_expired_session_keeps_the_text`, and with `web/system/test/settings/sessions.test.ts` `says_what_a_sign_out_here_deletes`.
- [x] 2.2 Ask in Hub, also while no page is open; prove with `clients/apps/general/test/sign_out_unsaved_test.dart` `signing_out_asks_and_deletes` and `an_expired_session_keeps_the_text`, and with `web/shell/test/browser/hub-kept-text.test.ts` `hub_counts_what_the_desktop_counts` and `hub_deletes_one_persons_text_and_key_only`.
- [x] 2.3 Ask the open windows before **Sign out everywhere** ends the sessions, and delete whatever happens after that; prove with `web/system/test/settings/sessions.test.ts` `a_window_that_stays_open_sends_nothing` and `web/shell/test/account-menu.test.ts` `a_window_that_refuses_keeps_sessions_and_text`, `nothing_stops_the_deletion_once_the_sessions_ended` and `sessions_that_did_not_end_keep_the_text`.

## 3. New notes (scope `files`)

Requires: files-notes-keep-unsaved group 1

- [ ] 3.1 Keep a note that was never saved; prove with `web/test/notes-kept.test.ts` `a_new_note_returns`, `a_lost_answer_makes_one_note` and `an_old_key_asks_first`, and in `e2e/notes-kept-live.test.ts`.

## 4. Proof

- [ ] 4.1 Check in Hub on the iPhone simulator and an Android emulator that the text is there after the app was stopped, and record the result. On a real iPhone or a simulator, check also that the empty page at the server's address reaches the same storage that Notes uses: count and delete, both with Notes open and after a restart of Hub. Until then nothing says that this is proven on a device.
- [ ] 4.2 Update `docs/notes.md` in plain words: what is kept, that it is not a backup, that somebody who can use your unlocked device can read it, that it stays without a time limit and how to remove it. It also says to give Stube an address of its own, because another program under the same name and port shares the browser's storage. Run the focused checks and the `verify` skill.
