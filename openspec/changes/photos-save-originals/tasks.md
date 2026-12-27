## 1. Authenticated album download

- [x] 1.1 Unblock the native save dialog with a cancellable album stream. Prove with album_zip_streams_for_this_session, album_zip_refuses_untrusted_address, album_zip_stops_on_denial, album_zip_cancel_stops_body and album_zip_redacts_transport_errors. Update the client guidance.
- [x] 1.2 Run client tests, strict analysis, spec-check and verify.
- [x] 1.3 Confirm required PR CI.

## 2. Save an album from iPhone and iPad Photos

- [x] 2.1 Wire the system SaveDialog to Photos and stage one ZIP. Prove with album_zip_saved_then_cleaned, album_zip_cancel_and_failure_clean_up and album_zip_stale_session_never_opens_picker.
- [x] 2.2 Offer the album action with a location warning and accurate completion. Prove with album_save_visible_to_viewer, album_save_denied_or_empty and album_save_cancel_is_not_success and album_zip_hidden_tab_never_opens_picker. Update the guide and UI skill.
- [x] 2.3 Run Flutter tests, visuals, analysis, verify and CI. Record outstanding native Files checks under #1833.

## 3. Library selection

- [x] 3.1 Reuse the save flow for 2–500 selected originals. Prove with selection_zip_only_chosen_items, selection_limit_and_denial and single_original_unchanged and selection_zip_refresh_revokes_pending_save. Run verify.
- [ ] 3.2 Confirm selection CI and record native Files evidence under #1833.

## 4. Save an album from Hub on iPhone and iPad

- [x] 4.1 Connect the existing Hub picker to embedded Photos. Prove with hub_zip_no_browser, hub_zip_cancel, hub_zip_revoked and android_copy_unchanged. Run verify and CI.

## 5. Save a selection from Hub on iPhone and iPad

- [x] 5.1 After groups 3 and 4, prove hub_selection_zip_only_chosen_items, hub_selection_cancel_cleans_scratch and hub_selection_denied through the same picker. Run verify and CI.

## 6. Save from Hub on Mac

- [x] 6.1 After group 5, use the native Mac save panel for albums and selections. Prove with mac_save_cancel_and_revocation and mac_save_complete_only and mac_save_unsafe_destination. Run verify and CI.
- [x] 6.2 Ship the destination entitlement check with the panel. Prove with test_native_signed_hub_only covering missing and false user-selected file access in signed metadata.

## 7. Name each export

- [x] 7.1 Name each ZIP after the album or "Photos" with the local date and time, on iPhone, iPad and Mac. Prove with `an_album_export_is_named_after_the_album_and_the_local_time`, `a_title_can_never_choose_a_folder_or_break_a_file_system`, `a_long_title_is_cut_between_characters`, `album_zip_saved_then_cleaned` and `selection_zip_only_chosen_items`.

