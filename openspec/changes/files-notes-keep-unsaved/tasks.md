The code starts after the follow-up to #3098 is on `main`, since both change how Notes saves.

## 1. Notes that exist (scope `files`)

- [ ] 1.1 Keep and delete the record; prove with `web/test/notes-kept.test.ts` `only_unconfirmed_text_is_kept`, `a_confirmed_text_is_deleted`, `newer_text_outlives_an_older_answer`, `an_attempt_is_kept_before_it_is_sent`, `a_joined_text_is_confirmed`, `no_text_the_server_has_is_kept`, `another_account_or_household_finds_nothing`, `the_key_cannot_be_read_out`, `no_text_or_title_is_logged` and `refused_storage_is_told`.
- [ ] 1.2 Bring the text back; prove with `web/test/notes-kept.test.ts` `the_text_returns_and_saves`, `a_change_made_meanwhile_is_kept`, `an_unanswered_attempt_is_settled_first`, `a_confirmed_text_without_a_version_is_found_by_its_hash`, `another_tab_keeps_its_text` and `without_access_the_words_can_be_copied_or_saved`.
- [ ] 1.3 Prove on a real server with `e2e/notes-kept-live.test.ts`: reload and closed tab without a connection, two tabs, a change by another person, and another account in the same browser.
- [x] 1.4 Keep other pages out; prove with `e2e/stored-pages-live.test.ts` `a_stored_page_cannot_read_the_text_or_use_the_key`, which opens stored HTML, SVG and XML files with a script, and `a_stored_script_runs_neither_in_a_page_nor_as_a_worker`, and `server/crates/stube/tests/stored_pages.rs` `every_way_to_a_stored_file_is_sandboxed`, for files, versions, shared links and WebDAV.

## 2. Signing out (scopes `ui`, `app-files`)

Requires: files-notes-keep-unsaved group 1

- [ ] 2.1 Ask on the desktop; prove with `web/shell/test/sign-out-unsaved.test.ts` `signing_out_asks_and_deletes`, `it_says_how_many_and_no_title`, `save_first_opens_notes`, `cancel_has_the_focus_and_changes_nothing`, `another_persons_text_stays` and `an_expired_session_keeps_the_text`.
- [ ] 2.2 Ask in Hub, also while no page is open; prove with `clients/apps/general/test/sign_out_unsaved_test.dart` `signing_out_asks_and_deletes` and `an_expired_session_keeps_the_text`.

## 3. New notes (scope `files`)

Requires: files-notes-keep-unsaved group 1

- [ ] 3.1 Keep a note that was never saved; prove with `web/test/notes-kept.test.ts` `a_new_note_returns`, `a_lost_answer_makes_one_note` and `an_old_key_asks_first`, and in `e2e/notes-kept-live.test.ts`.

## 4. Proof

- [ ] 4.1 Check in Hub on the iPhone simulator and an Android emulator that the text is there after the app was stopped, and record the result.
- [ ] 4.2 Update `docs/notes.md` in plain words: what is kept, that it is not a backup, that somebody who can use your unlocked device can read it, that it stays without a time limit and how to remove it. It also says to give Stube an address of its own, because another program under the same name and port shares the browser's storage. Run the focused checks and the `verify` skill.
