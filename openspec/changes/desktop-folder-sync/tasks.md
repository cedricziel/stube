# Tasks

## 0. Choose a Home folder on Linux

- [x] 0.1 Fail `loopback_redirect_survives_callback`, `only_direct_home_folders_are_offered` and `wrong_household_stops_before_request` first. Sign in through the browser and list pairable folders to unblock setup.

## 1. Take a document offline

- [x] 1.1 Start with `installed_before_crash_reuses_verified_bytes`, `interrupted_setup_resumes`, `pair_home_folder_opens_itinerary_offline` and `hidden_folder_creates_no_pairing`. Add folder selection, retention notice, exclusions and verified local copies. Update the client skill for running the new target.
- [x] 1.2 Start with `disconnect_keeps_drafts_and_stops_transfers` and `unsafe_names_and_links_stay_outside_pairing`. Show the local folder, last verified check and how to disconnect safely.

## 2. Receive edits from Files

- [x] 2.1 Fail `late_write_to_displaced_inode_remains_readable`, `oversized_remote_edit_pauses_only_that_item`, `remote_edit_reaches_unchanged_laptop` and `interrupted_download_preserves_original` first. Refresh ordinary documents safely while running and show pending or failed transfers.
- [x] 2.2 Fail `removed_document_never_deletes_other_copy` and `revoked_access_stops_reconciliation` first. Explain missing files, account changes and lost access without revealing hidden metadata.

## 3. Publish offline edits

- [x] 3.1 Start with `offline_refresh_is_retryable`, `watcher_retries_limited_listing`, `rejection_retains_inflight_draft`, `busy_replay_waits`, `rate_limit_keeps_session`, `restart_publishes_offline_edit_once_after_lost_reply`, `restart_replays_original_bytes_after_local_reedit` and `replacement_checks_content_version_after_metadata_change`. Persist immutable request bytes and later edits separately and conditionally replace only the reviewed version. Exercise the real Files service.

## 4. Resolve conflicts

- [x] 4.1 Start with `concurrent_edits_keep_both_drafts`, `edit_during_download_survives` and `late_remote_edit_reopens_conflict`. Let the member compare drafts and confirm the chosen result. Document setup, limits and recovery in the user guide.
- [ ] 4.2 Verify `concurrent_edits_keep_both_drafts` on a Linux laptop with a second editor in Files. Run focused Flutter tests, analysis, `make check-dart-visuals`, `make spec-check` and the verify skill. Require all applicable PR checks to pass.

## 5. Share the signed-in Linux session with the window

- [x] 5.1 Fail `concurrent_edits_keep_both_drafts`, `window_receives_verified_results`, `loopback_redirect_survives_callback` and `wrong_household_stops_before_request` first. Share one login, exclusive lock and progress reporting so the graphical client can resume an existing pairing without a second sync engine. Run Dart tests, analysis, spec checks, verify and required CI.

## 6. Pair and check from a Linux window

- [x] 6.1 Fail `pair_in_window_and_stop_on_denial`, `different_home_cannot_resume` and `cancelled_login_returns_to_setup` first. Offer graphical setup, automatic checks, progress and safe disconnect. Run Flutter tests, analysis, visual and spec checks and verify before PR. Require all applicable CI checks.

## 7. Launch the window from a Linux bundle

- [x] 7.1 Start with `flutter build linux --debug` failing without a Linux target. Add the Flutter Linux runner for the tested window, document the bundle and check the build, focused tests and verify before PR. Require all applicable CI.

## 8. Protect queued edits on revocation and disconnect

- [x] 8.1 Fail `forbidden_upload_stops_the_pass` and `disconnect_retains_superseded_upload`. Stop checks on a denied upload. Preserve queued document snapshots outside the pairing before forgetting it. Run focused tests, verify and required CI.

## 9. Choose a visible local folder

- [x] 9.1 Fail `pair_in_window_and_stop_on_denial`, `never_adopt_a_destination`, `replaced_destination_stops_before_transfer` and `hidden_folder_creates_no_pairing` first. Offer a private new folder directly inside the member's Linux home and a local file manager action. Verify Flutter tests, Linux build, analysis, visuals, spec checks, verify and required CI.
- [x] 9.2 Fail `replacement_before_install_cannot_receive_bytes` and `missing_upload_stops_the_pass` first. Validate the paired root on the same descriptor traversal as each read and install. Stop if upload presence is hidden. Run focused tests, verify and required CI.

## 10. Compare conflicting drafts in the window

- [x] 10.1 Fail `pending_publication_hides_compare`, `save_other_copy_and_review_again_after_race` and `denied_comparison_stops_checks` first. Offer a separate Files copy and explicit publication after review. Run Linux build, Flutter tests, analysis, visual and spec checks, verify and required CI.

## 11. Opt into new documents and subfolders

- [x] 11.1 Fail `nested_sync_requires_local_confirmation` and `denied_expansion_does_not_send_local_files` first. Offer the existing two-way creation mode with a local warning about existing files, clear persistence and the same disconnect. Run Flutter tests, Linux build, analysis, visual and spec checks, verify and required CI.

## 12. Verify a first Mac copy using shared desktop rules

- [x] 12.1 Fail `receive_verified_home`, `denial_stops_receive`, `stop_during_download` and `different_copy_is_retained` first. Share desktop eligibility and download checks with Hub, recheck Home before creating files and submit only a bounded report. Run core and Linux tests and analysis, spec checks, verify and required CI.

## 13. Pair inside Mac Hub

- [x] 13.1 Fail `mac_confirm_receive_and_stop` and `mac_denial_keeps_edits` first. Add the account entry, private destination, in-app confirmation, progress, Finder and safe local stop. Run General tests, analysis, visuals, OpenSpec, verify, Mac verification and required CI before landing.

## 14. Recover Linux folder sync from temporary network failures

- [x] 14.1 Start with failing `real_broken_tls_is_transient_and_keeps_pairing`, `command_retries_handshake_and_reuses_pending_upload`, `window_retries_handshake_and_preserves_pending_edit`, `certificate_verification_failure_is_terminal` and terminal denial coverage first. Share one narrow temporary-failure rule between the command and window for network interruptions with a valid token; retry on the next scheduled pass after a handshake break or timeout; keep denial, certificate rejection, account or household changes, replaced folders and corrupt drafts terminal; preserve pending snapshots and never replay a write blindly. Leave TokenManager and timed-out, busy or refused refresh behavior unchanged; defer refresh recovery to a separate design.
- [x] 14.2 Run focused Flutter tests, analysis, `make check-dart-visuals` and `make spec-check`. Coordinator handles server verification, required PR checks and merge. Linux synthetic proof does not close the physical acceptance boxes.
- [x] 14.3 Start with failing `stalled_headers_close_the_connection`, `stalled_body_closes_the_connection`, `stalled_tls_handshake_returns`, `stalled_publish_keeps_pending_and_reuses_key`, `stalled_download_installs_nothing` and `stalled_denial_body_stays_terminal` first. Abort stalled Files requests on Linux after 60 seconds without progress, preserve terminal denial when headers already reported 401, 403 or 404 even if the body stalls, leave uploader deadlines, shared transport and response metadata unchanged, and reuse pending keys so a stalled write is not replayed in the same pass. Run focused Flutter tests, analysis, format and `make spec-check`. Coordinator handles server verification, required PR checks and merge. Linux synthetic proof does not close the physical acceptance boxes.

## 15. Recover Linux folder sync from a revision during download

- [x] 15.1 Start with failing `revision_during_download_retries_next_pass`, `revision_during_first_download_continues`, `corrupt_download_stops`, `mismatch_reports_received_digest` and `mac_mismatch_installs_and_reports_nothing` first. Recheck a mismatched download once and continue on the next pass only when the fresh node proves the same managed document at a higher known content version with the received BLAKE3; otherwise stop with local bytes unchanged. Run focused Flutter tests, analysis, format and `make spec-check`. Coordinator handles verify, required PR checks and merge. Linux synthetic proof does not close the physical acceptance boxes.

## 16. Recover Linux folder sync after a refused final write

- [x] 16.1 Start with failing `refused_final_put_rotates_key_and_stops`, `restored_access_publishes_once_with_fresh_key`, `locked_final_put_rotates_key_but_ambiguous_409_keeps_key`, and the creation counterparts in `additions_test.dart`, first. On a definite HTTP 403 or 404 from the final content replacement with `If-Match` (plain `{blob}` body) or final file or folder create only, persist a fresh `Idempotency-Key` before stopping while preserving snapshot bytes and each request's original fields: `{blob}` body and `If-Match` for replacement, file `parent`, `name`, `blob` and `on_conflict: fail`, and folder `parent` and `name`; rethrow the denial and retry nothing in that pass. On explicit HTTP 409 `urn:stube:problem:files:locked` from the final content replacement or final file creation (folder creation does not currently emit it), renew the key before returning pending for the next pass; keep the original key for generic HTTP 409, timeouts, lost replies and transport errors. Keep existing 412 conflict handling, authorization, user edits, gateway, API and shared clients unchanged. Update the Linux design and spec.
- [x] 16.2 Run focused Flutter tests, analysis/format, `make spec-check`, `make check-dart-visuals` and the disposable CLI drill with the fixed client against the same server binary, requiring one new version, exact bytes, cleared pending, unchanged client registration and the original precondition after restore. Coordinator handles verification and review.

## 17. Recover Linux folder sync from a timed-out refresh

- [x] 17.1 Start with failing `timed_out_refresh_retries_once_then_authorizes_one_request`, `failed_timeout_retry_timeout_latches_without_further_sends`, `failed_timeout_retry_client_exception_latches_without_further_sends`, `failed_timeout_retry_service_unavailable_latches_without_further_sends`, `failed_timeout_retry_malformed_success_latches_without_further_sends`, `failed_timeout_retry_invalid_grant_latches_without_further_sends`, `first_service_unavailable_sends_no_retry`, `first_invalid_grant_sends_no_retry`, `first_handshake_failure_then_timeout_does_not_retry`, `retry_is_denied_when_monotonic_elapsed_reaches_35s`, `retry_is_denied_when_wall_elapsed_reaches_35s`, `timeout_after_unreachable_latches_without_retry`, `concurrent_callers_share_one_refresh_retry`, `timeout_retry_with_changed_household_latches_signed_out_without_sending`, `timeout_with_wrong_household_at_first_failure_latches_signed_out`, `repeated_offline_refresh_errors_retry_later_and_recover_without_latch`, `timed_out_refresh_retry_publishes_queued_edit_once_and_keeps_pairing` and `uploader_deadline_during_refresh_lookup_sends_no_cancelled_upload` first. Add the desktop-only single-flight token lookup, one immediate retry only for a first `timedOut` failure under both clock limits and the original household, `SignedOut` latch after failed or ineligible timeout and an abort trigger observed before the lookup and checked before sending so cancelled uploads send nothing. Count a thrown first lookup as an earlier failure and rethrow it unchanged. Leave `TokenManager`, shared client and server unchanged; do no immediate retry for refused, busy, revoked, missing-token or other failures, and preserve repeated offline recovery and pending drafts.
- [x] 17.2 Run focused `dart format`, `dart analyze --fatal-infos`, desktop `flutter test` and `make spec-check`, plus the disposable Linux CLI timed-refresh drill showing the queued edit publishes once, server advances once, pairing stays and the draft remains. Coordinator handles verify, PR, review and merge; synthetic proof does not close physical acceptance boxes.
