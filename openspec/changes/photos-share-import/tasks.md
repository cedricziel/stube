# Tasks

Each group is one PR, under about 500 changed lines, and every task stays unchecked until implemented. The change adds no route, no MCP tool, no migration and no OpenAPI change, so `make api-client` is not run and the server is untouched. Groups land in order; load the `stube-ui` and `ui-components` skills before groups 3, 4 and 5, and `stube-core-extension` before task 1.1. The last group runs the focused checks and `verify`.

**Slice 1 (the first usable deliverable) is groups 1 to 4, Android only:** share one or several photos or videos from another app, confirm account, household and an optional album on a sheet, and watch them reach the library once each over Wi-Fi (or with a per-share mobile-data opt-in), with a queue screen that shows status, retry, discard and a library check. It runs while the app is alive and resumes on the next open; it needs no background scheduler. iOS (groups 5 and 6) and background continuation (group 7) follow and do not block it.

## 1. Foundations: hashing, queue and staging (scopes `sdk`, `app-photos`)

Requires: mobile-apps groups 35, 36

- [ ] 1.1 Add a streaming `Blake3Hasher` interface to `stube_core` (additive; pure Dart or FFI chosen by a benchmark recorded in the PR, same hash for the official test vectors, constant memory) that `mobile-apps` 12.2 reuses; failing tests `blake3_matches_official_vectors`, `blake3_streams_a_1_gib_file_in_constant_memory`, `blake3_chunk_boundaries_do_not_change_the_hash`.
- [ ] 1.2 Add the `ImportQueue` drift database per `(server, account)` with `import_batch`, `import_item` (including `group_id` and `part` for Live Photo parts) and `landing_folder`, schema v1, and the `UploadStateStore` adapter for the item row; failing tests `schema_v1_creates_batch_item_and_landing_folder`, `newer_schema_is_refused`, `batch_for_another_account_is_refused`, `upload_state_round_trips_through_the_item_row`, `idempotency_keys_are_stored_before_the_request`, `each_key_belongs_to_one_request_body`, `landing_folder_is_per_account_and_household`.
- [ ] 1.3 Add the staging area with its owner and lease markers, phases (`staging`, `unconfirmed`, `confirmed`, `adopted`), bounds and sweeper; failing tests `too_many_items_stage_the_first_n_and_report_the_rest`, `low_free_space_refuses_the_item_only`, `stale_unconfirmed_dir_is_deleted_after_24h`, `fresh_lease_protects_the_dir`, `confirmed_unadopted_manifest_is_never_swept`, `another_accounts_dir_is_never_touched_or_counted`, `crash_after_copy_before_manifest_expires_only_after_24h`, `crash_after_manifest_before_row_is_adopted_once`, `confirmed_item_after_7_days_is_held_not_deleted`, `cap_reached_by_held_items_refuses_a_new_share`.

## 2. Import engine against a fake server (scope `app-photos`)

Requires: photos-share-import group 1

- [ ] 2.1 Plan and dedupe: in-batch hash dedupe, `assets/lookup`, `blobs/check`, per-part dedupe for Live Photo groups; failing tests `same_bytes_twice_in_one_share_uploads_once`, `library_hit_skips_upload_and_link`, `library_hit_adds_existing_asset_to_the_chosen_album`, `blob_present_not_in_library_links_without_bytes`, `trashed_or_hidden_copy_is_imported_as_a_new_file`, `similar_but_different_photo_is_imported`, `lookup_without_photos_read_pauses_with_access_reason`, `live_photo_part_already_in_library_imports_only_the_other`.
- [ ] 2.2 Landing folder: create a fresh private folder, never reuse by name, verify at execution; failing tests `name_taken_creates_the_next_free_name_without_reading_the_old_folder`, `recorded_folder_is_reused_only_after_verification`, `share_or_link_on_folder_or_ancestor_holds_the_batch`, `unreadable_share_state_holds_the_batch`, `deleted_folder_is_recreated_fresh`, `ensure_true_is_never_sent`, `forbidden_folder_read_holds_with_access_reason`, `second_account_never_uses_the_first_accounts_folder`.
- [ ] 2.3 Upload and link with stored `Idempotency-Key` per request body and the 409 and 422 rules (D5); failing tests `link_lost_response_replays_the_stored_response`, `name_conflict_same_blake3_records_the_existing_file`, `name_conflict_other_content_renames_under_a_new_key`, `name_conflict_with_a_folder_renames_without_reading_it`, `replace_is_never_sent`, `missing_blob_404_uploads_then_links`, `existing_node_read_denied_holds_the_item`, `reused_key_422_lists_the_folder_before_deciding`, `reused_key_422_never_rotates_and_resends_blindly`, `killed_mid_append_resumes_the_same_upload`, `insufficient_storage_pauses_naming_the_scope`, `payload_too_large_skips_the_item`, `rate_limited_waits_for_retry_after`, `unauthenticated_after_refresh_waits_for_sign_in`.
- [ ] 2.4 Live Photo groups in the queue: two parts, independent state, shared rename suffix, motion linked before still; failing tests `pair_parts_have_independent_keys_and_state`, `still_done_video_failed_retry_uploads_only_the_video`, `group_is_done_only_when_both_parts_are_done`, `conflict_rename_gives_both_parts_the_same_suffix`, `album_add_names_the_still_only`, `unpaired_by_the_server_still_completes_the_group`.
- [ ] 2.5 Wait for the asset, re-check the album at execution, add once, bounded; failing tests `album_add_waits_for_the_asset`, `asset_wait_parks_after_five_minutes_and_ends_after_24_hours`, `already_present_counts_as_added`, `not_found_skip_for_a_hidden_photo_is_reported_not_retried`, `album_add_retry_adds_once`, `album_not_found_keeps_items_in_the_library`, `album_forbidden_keeps_items_in_the_library`, `album_newly_shared_since_confirmation_holds_the_add`, `unreadable_album_share_state_holds_the_add`, `album_no_longer_writable_holds_the_add`, `album_id_changed_holds_the_add`, `photos_module_off_stages_nothing`.
- [ ] 2.6 Network policy and account isolation: Wi-Fi only default, metered counts as cellular, roaming never, per-share opt-in, household binding, cancel; failing tests `mobile_data_without_opt_in_waits_for_wifi`, `per_share_opt_in_applies_to_that_batch_only`, `roaming_never_uploads`, `batch_bound_to_confirmed_account_never_uses_another_token`, `household_mismatch_parks_the_batch_without_sending`, `switching_the_active_account_does_not_redirect_the_batch`, `sign_out_deletes_batches_uploads_and_staging`, `cancel_aborts_the_upload_and_deletes_staging`, `cancel_keeps_files_already_linked`.

## 3. Destination rules and confirmation sheet (scope `app-photos`)

Requires: photos-share-import group 2

- [ ] 3.1 Destination rules as pure Dart: offered albums, the private default, the shared and unknown acknowledgement, the stored snapshot; failing tests `private_by_default_adds_to_no_album`, `shared_album_requires_explicit_acknowledgement`, `unknown_sharing_state_counts_as_shared`, `missing_role_counts_as_shared`, `read_only_role_albums_are_not_offered`, `denied_album_list_still_allows_an_import_without_an_album`, `import_never_creates_a_share_or_link`.
- [ ] 3.2 The confirmation sheet on `StubeSheet` and `StubeProgressRow`, in the app, with the account picker, the household line, the total size, the mobile-data opt-in and the per-item status; failing widget tests `sheet_names_account_server_and_household`, `second_account_selects_its_own_album_list`, `sheet_with_no_account_says_sign_in_and_stages_nothing`, `dismissing_the_sheet_deletes_staging_and_sends_nothing`, `confirm_is_disabled_until_a_shared_album_is_acknowledged`, `mixed_share_names_the_items_left_out`, `sheet_shows_total_size_and_the_mobile_data_choice`.

## 4. Android intake and the first usable queue (scope `app-photos`)

Requires: photos-share-import groups 2, 3

- [ ] 4.1 Add the `ACTION_SEND` and `ACTION_SEND_MULTIPLE` filters for `image/*` and `video/*` to the Photos manifest, with no new permission and no General app filter; failing tests `manifest_filters_accept_only_image_and_video`, `manifest_adds_no_permission`, `general_app_manifest_has_no_image_or_video_filter` (extend the existing manifest test).
- [ ] 4.2 Kotlin streaming copy into private staging behind a `MethodChannel`, handling `onNewIntent`, unreadable URIs and non-media items, with `setRequireOriginal` only under an existing grant; failing tests `copies_a_large_uri_in_chunks_without_loading_it`, `unreadable_uri_marks_the_item_and_continues`, `non_media_item_is_rejected`, `copy_is_byte_identical_to_the_source`, `require_original_is_not_used_without_media_location_grant`, `handoff_survives_process_death_after_confirm`, `still_and_video_in_one_send_are_two_plain_items`, `motion_photo_is_one_file`.
- [ ] 4.3 Foreground import end to end with progress and cancel; failing tests `share_to_upload_end_to_end_against_the_fake_server`, `cancel_from_the_progress_row_cleans_up`, `second_share_while_running_joins_the_queue`.
- [ ] 4.4 Queue screen with status, retry, discard and a library check: every state and reason of the failure table with its next step, "held" decisions (folder, album, unconfirmed result), the 7-day "retry or discard" prompt, and a hash check against `assets/lookup` for finished items; failing widget tests `each_failure_reason_has_text_and_a_next_step`, `done_is_shown_only_for_confirmed_files`, `album_step_is_reported_separately`, `held_item_offers_retry_and_discard`, `discard_deletes_only_that_items_staging`, `verify_marks_an_item_missing_when_lookup_finds_nothing`, `queue_says_it_continues_when_the_app_is_opened`.

## 5. iOS Share extension and App Group handoff (scope `app-photos`)

Requires: photos-share-import groups 2, 3

- [ ] 5.1 Spike on real devices (Photos, Files, Messages and Safari as senders, iOS 17.4 and current): record the type identifiers each sender registers for a Live Photo, a HEIC, a JPEG and a movie, and which of them load as readable files; write the result into this change's spec scenarios for Live Photo recognition. Failing check: `live_photo_recognition_rule_matches_the_recorded_providers` (a Swift test over recorded provider fixtures).
- [ ] 5.2 Add the App Group snapshot written by the app (account labels, households, owned albums with `shared` and `role`, `updatedAt`; no token) and its removal on sign-out; failing Dart tests `snapshot_contains_no_token`, `snapshot_lists_only_signed_in_accounts`, `sign_out_removes_the_account_from_the_snapshot`, `snapshot_marks_unknown_sharing_state`.
- [ ] 5.3 Add the `dev.stube.photos.share` extension target: dictionary activation rule, file-representation copy in small chunks into the group container with owner and lease markers, atomic `manifest.json`, SwiftUI sheet with system fonts and colours, "next time you open it" wording; failing XCTests `activation_rule_is_not_truepredicate`, `copy_peak_memory_does_not_grow_with_file_size`, `heic_is_copied_without_conversion`, `unsupported_provider_is_left_out`, `stale_snapshot_asks_to_open_the_app`, `unconfirmed_manifest_is_never_picked_up`, `manifest_is_written_by_atomic_rename`, `live_photo_with_both_parts_stages_two_files`, `live_photo_with_one_part_stages_the_still_and_says_so`, `sheet_strings_match_the_flutter_sheet`.
- [ ] 5.4 App adoption of confirmed manifests, idempotent by batch id, then the same engine and queue screen; failing tests `confirmed_manifest_creates_one_batch`, `manifest_picked_up_twice_creates_one_batch`, `manifest_for_a_signed_out_account_is_deleted`, `extension_killed_after_confirm_still_imports_on_next_open`, `sweeper_never_deletes_an_unadopted_confirmed_manifest`.

## 6. iOS signing, entitlements and CI (scope `ci`)

Requires: photos-share-import group 5

A real prerequisite: the Apple Developer account owner creates App ID `dev.stube.photos.share` and App Group `group.dev.stube.photos` and enables the group on both IDs. Nothing here runs a signed build, an upload or `match nuke`; unsigned lanes need none of it.

- [ ] 6.1 Teach `clients/fastlane/Fastfile` two bundle ids for Photos in `match` and `export_options`, and teach `verify_signed_entitlements` to check the app and `PlugIns/*.appex` (App Group on both, no unexpected capability, applinks and webcredentials kept); failing tests in `scripts/tests/test_fastlane_config.py` `photos_signs_both_bundle_ids`, `photos_export_options_name_both_profiles`, `entitlement_check_covers_the_appex`, `entitlement_check_fails_without_the_app_group`, `general_app_config_is_unchanged`.
- [ ] 6.2 Keep unsigned lanes compiling the extension and record the portal and profile steps next to the existing signing notes; failing check `photos_unsigned_builds_the_extension_target` (the `photos_unsigned` lane output lists the appex).

## 7. Background continuation (scope `app-photos`)

Requires: mobile-apps groups 13, 15, 16; photos-share-import groups 4, 5

Starts only after the scheduling groups exist; it extends them and does not duplicate them. Slice 1 and iOS v1 do not wait for it.

- [ ] 7.1 Android: continue the queue in the user-initiated data-transfer job (API 34+) or the `dataSync` foreground service (API 29 to 33) with the progress notification; failing instrumented tests `queue_continues_after_the_app_is_backgrounded`, `job_stop_leaves_items_resumable`, `no_notification_permission_still_imports_in_foreground`.
- [ ] 7.2 iOS: continue the queue through the background `URLSession` and `BGProcessingTask`; failing tests `background_session_completes_a_staged_upload`, `expired_task_leaves_items_resumable`, `low_data_mode_waits_for_the_user`.
- [ ] 7.3 Replace the "continues when you open the app" note with the real state on both platforms; failing widget test `status_note_reflects_background_availability`.

## 8. Guide and final verification (scopes `app-photos`, `openspec`)

Requires: photos-share-import groups 4, 5

- [ ] 8.1 User guide `docs/photos-share-import.md` with synthetic captures of the sheet in both themes (reproducible command beside each image, labelled real-widget renders), the OS limits and what each platform withholds, the v1 iOS "completes the next time you open the app, with no OS guarantee" behaviour, the Wi-Fi default with the mobile-data opt-in, and what a held item means; update `.claude/skills/stube-ui/SKILL.md` for the native iOS sheet exception; add the manual device checks (Android and iPhone, real share sheets, a real Live Photo) to `clients/TESTING.md`; failing checks `scripts/check-dart-visuals.py` and the docs link test.
- [ ] 8.2 Run the focused checks of every landed group, `make check`, the `verify` skill and CI on the merged stack, then tick this change's tasks; no failing test of its own.
