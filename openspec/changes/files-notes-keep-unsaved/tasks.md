The code starts after the follow-up to #3098 is on `main`, since both change how Notes saves.

## 1. Notes that exist (scope `files`)

- [ ] 1.1 Keep and delete the record; prove with `web/test/notes-kept.test.ts` `only_unconfirmed_text_is_kept`, `a_confirmed_text_is_deleted`, `newer_text_outlives_an_older_answer`, `another_account_or_household_finds_nothing`, `the_key_cannot_be_read_out`, `no_text_or_title_is_logged` and `refused_storage_is_told`.
- [ ] 1.2 Bring the text back; prove with `web/test/notes-kept.test.ts` `the_text_returns_and_saves`, `a_change_made_meanwhile_is_kept`, `another_tab_keeps_its_text` and `without_access_the_words_can_be_copied_or_saved`.
- [ ] 1.3 Prove on a real server with `e2e/notes-kept-live.test.ts`: reload and closed tab without a connection, two tabs, a change by another person, and another account in the same browser.

## 2. Signing out (scopes `ui`, `app-files`)

Requires: files-notes-keep-unsaved group 1

- [ ] 2.1 Ask on the desktop; prove with `web/shell/test/sign-out-unsaved.test.ts` `signing_out_asks_and_deletes`, `save_first_opens_notes`, `cancel_changes_nothing`, `another_persons_text_stays` and `an_expired_session_keeps_the_text`.
- [ ] 2.2 Ask in Hub, also while no page is open; prove with `clients/apps/general/test/sign_out_unsaved_test.dart` `signing_out_asks_and_deletes` and `an_expired_session_keeps_the_text`.

## 3. New notes (scope `files`)

Requires: files-notes-keep-unsaved group 1

- [ ] 3.1 Keep a note that was never saved; prove with `web/test/notes-kept.test.ts` `a_new_note_returns`, `a_lost_answer_makes_one_note` and `an_old_key_asks_first`, and in `e2e/notes-kept-live.test.ts`.

## 4. Proof

- [ ] 4.1 Check in Hub on the iPhone simulator and an Android emulator that the text is there after the app was stopped, and record the result.
- [ ] 4.2 Update `docs/notes.md` with what is kept and what it does not protect against. Run the focused checks and the `verify` skill.
