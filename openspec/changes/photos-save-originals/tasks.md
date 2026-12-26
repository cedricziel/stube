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

## 4. Follow-up Hub

- [ ] 4.1 Enable album and selection saving in Hub on iPhone and iPad, then a native Mac save panel. Prove with hub_zip_no_browser, mac_save_cancel_and_revocation and android_copy_unchanged. Run verify and CI.
