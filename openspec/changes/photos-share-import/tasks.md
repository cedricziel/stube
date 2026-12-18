# Tasks

Each group is one PR, under about 500 changed lines, and every task stays unchecked until implemented. The change adds no route, no MCP tool, no migration and no OpenAPI change, so `make api-client` is not run and the server is untouched. Groups land in order; load the `stube-ui` and `ui-components` skills before groups 3, 4 and 5, and `stube-core-extension` before task 1.1. The last group runs the focused checks and `verify`.

## 1. Foundations: hashing, queue and staging (scopes `sdk`, `app-photos`)

Requires: mobile-apps groups 35, 36

- [ ] 1.1 Add a streaming `Blake3Hasher` interface to `stube_core` (additive; pure Dart or FFI chosen by a benchmark recorded in the PR, same hash for the official test vectors, constant memory) that `mobile-apps` 12.2 reuses; failing tests `blake3_matches_official_vectors`, `blake3_streams_a_1_gib_file_in_constant_memory`, `blake3_chunk_boundaries_do_not_change_the_hash`.
- [ ] 1.2 Add the `ImportQueue` drift database per `(server, account)` with `import_batch` and `import_item`, schema v1, and the `UploadStateStore` adapter for the item row; failing tests `schema_v1_creates_batch_and_item`, `newer_schema_is_refused`, `batch_for_another_account_is_refused`, `upload_state_round_trips_through_the_item_row`, `idempotency_keys_are_stored_before_the_request`.
- [ ] 1.3 Add the staging area with its bounds and sweeper (item cap, total-size cap, free-space floor, 24 h unconfirmed TTL, 7-day confirmed TTL, orphan sweep, excluded from backup); failing tests `too_many_items_stage_the_first_n_and_report_the_rest`, `low_free_space_refuses_the_item_only`, `orphan_staging_dir_is_deleted_after_24h`, `unconfirmed_batch_is_deleted_after_24h`, `confirmed_item_expires_after_7_days`, `staging_is_not_readable_for_another_account`.

## 2. Import engine against a fake server (scope `app-photos`)

Requires: photos-share-import group 1

- [ ] 2.1 Plan and dedupe: in-batch hash dedupe, `assets/lookup`, `blobs/check`; failing tests `same_bytes_twice_in_one_share_uploads_once`, `library_hit_skips_upload_and_link`, `library_hit_adds_existing_asset_to_the_chosen_album`, `blob_present_not_in_library_links_without_bytes`, `similar_but_different_photo_is_imported`, `lookup_without_photos_read_pauses_with_access_reason`.
- [ ] 2.2 Upload and link into `Shared to Stube/` with stored `Idempotency-Key`, the 409 same-or-different-content rule and the D13 problem mapping; failing tests `link_lost_response_replays_the_stored_response`, `name_conflict_same_blake3_records_the_existing_file`, `name_conflict_other_content_renames`, `forbidden_link_pauses_with_access_reason`, `killed_mid_append_resumes_the_same_upload`, `insufficient_storage_pauses_naming_the_scope`, `payload_too_large_skips_the_item`, `rate_limited_waits_for_retry_after`, `reused_key_422_uses_a_new_key_once`, `unauthenticated_after_refresh_waits_for_sign_in`.
- [ ] 2.3 Wait for the asset and add to the album, bounded; failing tests `album_add_waits_for_the_asset`, `asset_wait_parks_after_five_minutes_and_ends_after_24_hours`, `already_present_counts_as_added`, `album_add_retry_adds_once`, `album_not_found_keeps_items_in_the_library`, `album_forbidden_keeps_items_in_the_library`, `photos_module_off_stages_nothing`.
- [ ] 2.4 Account isolation and cancel; failing tests `batch_bound_to_confirmed_account_never_uses_another_token`, `household_mismatch_parks_the_batch_without_sending`, `switching_the_active_account_does_not_redirect_the_batch`, `sign_out_deletes_batches_uploads_and_staging`, `cancel_aborts_the_upload_and_deletes_staging`, `cancel_keeps_files_already_linked`.

## 3. Destination rules and confirmation sheet (scope `app-photos`)

Requires: photos-share-import group 2

- [ ] 3.1 Destination rules as pure Dart: offered albums, the private default, the shared and unknown acknowledgement; failing tests `private_by_default_adds_to_no_album`, `shared_album_requires_explicit_acknowledgement`, `unknown_sharing_state_counts_as_shared`, `missing_role_counts_as_shared`, `read_only_role_albums_are_not_offered`, `denied_album_list_still_allows_an_import_without_an_album`, `import_never_creates_a_share_or_link`.
- [ ] 3.2 The confirmation sheet on `StubeSheet` and `StubeProgressRow`, in the app, with the account picker, the household line and the per-item status; failing widget tests `sheet_names_account_server_and_household`, `second_account_selects_its_own_album_list`, `sheet_with_no_account_says_sign_in_and_stages_nothing`, `dismissing_the_sheet_deletes_staging_and_sends_nothing`, `confirm_is_disabled_until_a_shared_album_is_acknowledged`, `mixed_share_names_the_items_left_out`.

## 4. Android intake (scope `app-photos`)

Requires: photos-share-import groups 2, 3

- [ ] 4.1 Add the `ACTION_SEND` and `ACTION_SEND_MULTIPLE` filters for `image/*` and `video/*` to the Photos manifest, with no new permission and no General app filter; failing tests `manifest_filters_accept_only_image_and_video`, `manifest_adds_no_permission`, `general_app_manifest_has_no_image_or_video_filter` (extend the existing manifest test).
- [ ] 4.2 Kotlin streaming copy into private staging behind a `MethodChannel`, handling `onNewIntent`, unreadable URIs and non-media items, with `setRequireOriginal` only under an existing grant; failing tests `copies_a_large_uri_in_chunks_without_loading_it`, `unreadable_uri_marks_the_item_and_continues`, `non_media_item_is_rejected`, `copy_is_byte_identical_to_the_source`, `require_original_is_not_used_without_media_location_grant`, `handoff_survives_process_death_after_confirm`.
- [ ] 4.3 Foreground import with progress, cancel and the "continues when you open the app" note; failing tests `share_to_upload_end_to_end_against_the_fake_server`, `cancel_from_the_progress_row_cleans_up`, `second_share_while_running_joins_the_queue`.

## 5. iOS Share extension and App Group handoff (scope `app-photos`)

Requires: photos-share-import groups 2, 3

- [ ] 5.1 Add the App Group snapshot written by the app (account labels, households, owner albums with `shared` and `role`, `updatedAt`; no token) and its removal on sign-out; failing Dart tests `snapshot_contains_no_token`, `snapshot_lists_only_signed_in_accounts`, `sign_out_removes_the_account_from_the_snapshot`, `snapshot_marks_unknown_sharing_state`.
- [ ] 5.2 Add the `dev.stube.photos.share` extension target: dictionary activation rule, file-representation copy in 64 KiB chunks into the group container, SwiftUI sheet with system fonts and colours, `manifest.json`; failing XCTests `activation_rule_is_not_truepredicate`, `copy_peak_memory_stays_under_the_limit_for_a_500_mb_file`, `heic_is_copied_without_conversion`, `unsupported_provider_is_left_out`, `stale_snapshot_asks_to_open_the_app`, `unconfirmed_manifest_is_never_picked_up`, `sheet_strings_match_the_flutter_sheet`.
- [ ] 5.3 App pickup of confirmed manifests, idempotent by batch id, then the same engine; failing tests `confirmed_manifest_creates_one_batch`, `manifest_picked_up_twice_creates_one_batch`, `manifest_for_a_signed_out_account_is_deleted`, `extension_killed_after_confirm_still_imports`.

## 6. iOS signing, entitlements and CI (scope `ci`)

Requires: photos-share-import group 5

A real prerequisite: the Apple Developer account owner creates App ID `dev.stube.photos.share` and App Group `group.dev.stube.photos` and enables the group on both IDs. Nothing here runs a signed build, an upload or `match nuke`; unsigned lanes need none of it.

- [ ] 6.1 Teach `clients/fastlane/Fastfile` two bundle ids for Photos in `match` and `export_options`, and teach `verify_signed_entitlements` to check the app and `PlugIns/*.appex` (App Group on both, no unexpected capability, applinks and webcredentials kept); failing tests in `scripts/tests/test_fastlane_config.py` `photos_signs_both_bundle_ids`, `photos_export_options_name_both_profiles`, `entitlement_check_covers_the_appex`, `entitlement_check_fails_without_the_app_group`, `general_app_config_is_unchanged`.
- [ ] 6.2 Keep unsigned lanes compiling the extension and record the portal and profile steps next to the existing signing notes; failing check `photos_unsigned_builds_the_extension_target` (the `photos_unsigned` lane output lists the appex).

## 7. Background continuation (scope `app-photos`)

Requires: mobile-apps groups 13, 15, 16; photos-share-import groups 4, 5

Starts only after the scheduling groups exist; it extends them and does not duplicate them.

- [ ] 7.1 Android: continue the queue in the user-initiated data-transfer job (API 34+) or the `dataSync` foreground service (API 29 to 33) with the progress notification; failing instrumented tests `queue_continues_after_the_app_is_backgrounded`, `job_stop_leaves_items_resumable`, `no_notification_permission_still_imports_in_foreground`.
- [ ] 7.2 iOS: continue the queue through the background `URLSession` and `BGProcessingTask`; failing tests `background_session_completes_a_staged_upload`, `expired_task_leaves_items_resumable`, `low_data_mode_waits_for_the_user`.
- [ ] 7.3 Replace the "continues when you open the app" note with the real state on both platforms; failing widget test `status_note_reflects_background_availability`.

## 8. Status, guide and final verification (scopes `app-photos`, `openspec`)

Requires: photos-share-import groups 4, 5, 7

- [ ] 8.1 Queue status and named failure surfaces: per-item and per-batch reasons for every row of the failure table in the design, with the next step; failing widget tests `each_failure_reason_has_text_and_a_next_step`, `done_is_shown_only_for_confirmed_files`, `album_step_is_reported_separately`.
- [ ] 8.2 User guide `docs/photos-share-import.md` with synthetic captures of the sheet in both themes (reproducible command beside each image, labelled real-widget renders), the OS limits and what each platform withholds; update `.claude/skills/stube-ui/SKILL.md` for the native iOS sheet exception; add the manual device checks (Android and iPhone, real share sheets) to `clients/TESTING.md`; failing checks `scripts/check-dart-visuals.py` and the docs link test.
- [ ] 8.3 Run the focused checks of groups 1 to 7, `make check`, the `verify` skill and CI on the merged stack, then tick this change's tasks; no failing test of its own.
