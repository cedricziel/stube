# Tasks

Each group is one PR (< ~500 changed lines). Test names are the failing tests to write first; Dart tests live next to the package they test (`test/` for unit and widget tests, `integration_test/` for device tests). `Requires:` lines cite core changes. Dependencies on MVP changes written in parallel (`files`, `photos`, `client-architecture`) are "Depends on (cross-change)" notes naming the need from design.md; they become `Requires:` lines once those changes have task groups. This change alters no OpenAPI operation, so no group regenerates the Dart client; groups that need newer server endpoints require the owning change's client regeneration group.

## 1. Workspace and CI for Flutter packages (scopes `ci`, `ui`)

Requires: api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [ ] 1.1 Add empty Flutter packages `clients/packages/stube_ui`, `stube_module`, `stube_photos` and apps `clients/apps/photos`, `clients/apps/general` (bundle and application ids `dev.stube.photos`, `dev.stube.general`; iOS 17, Android API 29) to the pub workspace with the repository's strict `analysis_options.yaml`; failing tests `app_boots_to_placeholder_screen` in each app.
- [ ] 1.2 Extend `make dart-check` with `flutter analyze --fatal-infos` and `flutter test` for Flutter members, keeping `dart test` for pure-Dart packages; prove by pushing a branch with an analyzer info in `stube_ui` and seeing `make check` fail.
- [ ] 1.3 Add a `check-dart-visuals` script to `make check` that fails on `Color(`, `Colors.`, `TextStyle(` with literal sizes, and `EdgeInsets` literals outside `stube_ui/lib/src/tokens`; failing test in `scripts/tests/test_check_dart_visuals.py` `test_flags_literal_color_in_app`, `test_allows_generated_tokens`.

## 2. stube_ui: theme from tokens (scope `ui`)

Depends on (cross-change): client-architecture N-CA7 (Dart token output). Until it lands, a DTCG fixture and its generated file are committed under `stube_ui/lib/src/tokens/` and replaced by the pipeline's output.

- [ ] 2.1 `StubeTheme.light()`/`dark()` building `ThemeData` from the generated colour and type roles, plus `StubeTokens` `ThemeExtension` (spacing, radius, elevation, motion); failing tests `theme_uses_token_primary_for_color_scheme`, `dark_theme_uses_dark_roles`, `tokens_extension_lerps`.
- [ ] 2.2 `StubeIcons` name map with fallback; failing tests `known_icon_name_resolves`, `unknown_icon_name_falls_back_to_module_icon`.

## 3. stube_ui: state components (scope `ui`)

- [ ] 3.1 `StubeEmptyState`, `StubeLoading`, `StubeOfflineBanner`, `StubeProblemView` (by problem `type`, `title`, `detail`, `trace_id`, `Retry-After`); failing widget tests `problem_view_forbidden_has_no_retry`, `problem_view_rate_limited_enables_retry_after_delay`, `problem_view_shows_trace_id_for_internal`, `offline_banner_announces_to_screen_reader`.
- [ ] 3.2 Golden tests for the four components in light and dark at text scale 1.0 and 2.0 (Linux CI only); failing goldens `state_components_light_1x`, `state_components_dark_2x`.

## 4. stube_ui: layout and list components (scope `ui`)

- [ ] 4.1 `StubeScaffold` (bottom bar up to 4 plus "More", rail on wide screens), `StubeSettingsTile` set, `StubeProgressRow`, `StubeSheet`; failing widget tests `scaffold_shows_more_after_four_destinations`, `scaffold_uses_rail_above_600dp`, `settings_switch_tile_toggles_and_has_semantics`, `progress_row_reports_value_to_semantics`.
- [ ] 4.2 `StubeMediaGrid` (sections with sticky headers, fixed extents, 3/5/7 columns by pinch, selection mode, video badge); failing widget tests `grid_builds_only_visible_tiles`, `pinch_changes_column_count`, `selection_announces_selected_state`, `tiles_meet_tap_target_guideline`.

## 5. stube_core: server registry and discovery (scope `sdk`)

Requires: core-foundation group 13 ("Discovery (`stube`, `clients/packages/stube_core`)")

- [ ] 5.1 `ServerRegistry` (add by URL with `https` default, release/debug origin rules, `public_url` switch prompt, persisted servers); failing tests `adds_https_server_from_bare_host`, `release_build_rejects_plain_http`, `debug_build_accepts_emulator_loopback`, `not_a_stube_server_stores_nothing`, `public_url_mismatch_requires_confirmation`.
- [ ] 5.2 OIDC metadata fetch and cache from `links.openid-configuration`; failing tests `metadata_cached_for_cache_control_lifetime`, `missing_openid_link_is_error`.

## 6. stube_core: browser sign-in with PKCE (scope `sdk`)

Requires: identity group 12 ("Authorization endpoint, prompt and consent"); identity group 13 ("Token endpoint: code, refresh, ID token"); identity group 10 ("Client registry and dynamic registration", with amendment A1: per-app redirect URIs)

- [ ] 6.1 `OAuthClient.authorize` building the request (S256, `state`, `nonce`, `resource`, per-app redirect, scopes per app) behind a `BrowserAuthenticator` interface; failing tests `authorize_url_has_s256_challenge_and_resource`, `scopes_include_enabled_module_scopes`.
- [ ] 6.2 Callback handling and code exchange with ID token validation (`jose_plus`); failing tests `mismatched_state_makes_no_token_request`, `wrong_iss_makes_no_token_request`, `id_token_with_wrong_nonce_is_rejected`, `access_denied_stores_nothing`, `cancel_returns_without_error`.
- [ ] 6.3 Flutter `BrowserAuthenticator` on `flutter_web_auth_2` (ASWebAuthenticationSession, Custom Tabs) and per-app redirect scheme registration in both apps; failing test `photos_app_registers_dev_stube_photos_scheme` (manifest and Info.plist check) and the manual checklist item "passkey and federation sign-in on a device" in `clients/TESTING.md`.

## 7. stube_core: token storage and refresh (scope `sdk`)

Requires: identity group 14 ("Token verifier, revocation, introspection")

- [ ] 7.1 `SecretStore` interface with the Flutter keystore implementation (after-first-unlock, device-only, excluded from backups); failing tests `refresh_token_is_never_written_to_shared_preferences`, `access_token_is_not_persisted`.
- [ ] 7.2 `TokenManager.refresh` with the per-account file lock, re-read after lock, fsync before use; failing tests `concurrent_isolates_send_one_refresh_request` (two `Isolate.spawn` workers against a fake token endpoint), `lost_refresh_response_keeps_stored_token`, `invalid_grant_marks_account_signed_out`.
- [ ] 7.3 `stube_api` auth interceptor: refresh once on 401 `unauthenticated` and repeat with the same `Idempotency-Key`; failing tests `expired_token_mutation_retries_with_same_idempotency_key`, `second_401_signs_out`, `step_up_required_starts_max_age_zero_flow`.

## 8. stube_core: household switching and sign-out (scope `sdk`)

Requires: identity group 17 ("Token exchange and service accounts"); identity group 21 ("`/api/v1/me` endpoints")

- [ ] 8.1 `switchHousehold` by token exchange under the refresh lock; caches keyed by (server, account, household); failing tests `switch_exchanges_refresh_token_with_household`, `switch_to_left_household_keeps_current`, `caches_are_isolated_per_household`.
- [ ] 8.2 `signOut` (revoke best effort, delete secret, cancel scheduled work via a registered hook, keep ledger, confirm before deleting caches); failing tests `sign_out_offline_deletes_secret`, `sign_out_invokes_backup_cancel_hook`, `sign_out_keeps_backup_ledger`.

## 9. stube_core: local store and sync engine (scope `sdk`)

Requires: api-gateway group 12 ("Changes (scope `server`)"); jobs-and-events group 19 ("Dart client")

- [ ] 9.1 drift database per (server, account) with `sync_state`, `event_position`, `object_cache`, `media_cache` (D5) and newer-schema reset; failing tests `schema_v1_creates_tables`, `newer_user_version_resets_cache_db`.
- [ ] 9.2 `SyncEngine` full and incremental sync against a fake server implementing RFC 8620 `/changes` semantics; failing tests `state_stored_with_applied_changes_in_one_transaction`, `killed_after_first_page_resumes_from_its_state`, `destroyed_ids_deleted_locally`, `full_sync_resumes_at_interrupted_page`.
- [ ] 9.3 Error paths and triggers: 410 full resync with deletion of unseen rows, 404 removal, 403 "No access", `EventStream` `state` coalescing (1 s) and `reset`; failing tests `cannot_calculate_changes_runs_full_resync`, `not_found_removes_collection`, `forbidden_marks_no_access_without_delete`, `state_events_coalesce_within_one_second`, `reset_resyncs_all_registered`.
- [ ] 9.4 `MediaCache` (LRU, pinned recent thumbnails, configurable limit) and `Connectivity` (network errors only); failing tests `evicts_lru_unpinned_until_below_limit`, `server_error_is_not_offline`.

## 10. Photos app: backup ledger, scan and hashing (scope `app-photos`)

Requires: blob-storage group 16 ("OpenAPI and Dart client")

- [ ] 10.1 `BackupLedger` (D6 schema) and `LibrarySource` on `photo_manager` with resources (original, Live Photo video, RAW+JPEG, edited rendition naming); failing tests `live_photo_yields_heic_and_mov`, `edited_after_backup_yields_dated_edited_name`, `unchanged_done_asset_is_not_read`.
- [ ] 10.2 Hashing into a temp file with free-space guard; benchmark integration test `hash_100mb_under_3s` on the reference emulator profile (records the result; if it misses the goal, an FFI BLAKE3 replaces the hasher behind the same interface in this group); failing tests `low_free_space_marks_item_waiting`, `temp_file_deleted_after_done`.

## 11. Photos app: dedupe, upload and link (scope `app-photos`)

Requires: blob-storage group 7 ("Check before upload"); blob-storage group 10 ("Resumable uploads: completion and quotas")
Depends on (cross-change): files N-F1 (create from upload claim with conflict policy), N-F3 (device marker, home space root).

- [ ] 11.1 Spike: `background_downloader` upload task with `PATCH`, custom headers and a file body from an offset on iOS 17 and 26 simulators; failing integration test `background_patch_upload_sends_upload_offset`. If it fails, add a Swift `URLSession` plugin in this group instead.
- [ ] 11.2 Planner pipeline check → create → append → link with ledger-stored upload URL and `Idempotency-Key`; failing tests against a fake server `present_hash_links_without_upload`, `creation_retry_reuses_key_and_location`, `mismatching_offset_heads_and_resumes`, `killed_mid_append_resumes_same_upload`, `digest_mismatch_retries_once_then_fails`, `expired_upload_starts_new_one`.
- [ ] 11.3 `FilesTarget`: device folder by id, `<yyyy>/<mm>` folders on demand, name collision suffixes, identical-content collision returns existing, 404 folder pause, 403 access pause, device rename; failing tests `link_lost_response_returns_existing_file`, `same_name_different_content_gets_suffix_2`, `deleted_device_folder_pauses_backup`, `forbidden_link_pauses_with_access_reason`, `rename_device_renames_folder`.

## 12. Photos app: policies, limits and run lock (scope `app-photos`)

- [ ] 12.1 `BackupPolicy` evaluation (network classes incl. metered and Low Data Mode, roaming, battery saver, charging, videos) and explicit-run override; failing tests `wifi_only_waits_on_cellular`, `cellular_photos_only_defers_videos`, `metered_wifi_counts_as_cellular`, `battery_saver_stops_after_current_request`, `explicit_run_ignores_battery_saver_not_network`.
- [ ] 12.2 Problem handling per D17 (507 pause with scope and 6 h recheck, 413 skip, 429/503 `Retry-After`, backoff with jitter) and the cross-isolate run lock with transfer limits; failing tests `insufficient_storage_pauses_with_scope`, `payload_too_large_skips_item`, `rate_limited_waits_retry_after`, `second_run_exits_when_locked`, `cellular_limits_to_one_transfer`.

## 13. Photos app: Android scheduling (scope `app-photos`)

- [ ] 13.1 WorkManager periodic work with policy constraints, MediaStore content-URI trigger, stop handling; failing instrumented tests (`WorkManagerTestInitHelper`) `periodic_work_has_unmetered_constraint_for_wifi_only`, `content_trigger_enqueues_run`, `stopped_run_abandons_current_request`.
- [ ] 13.2 User-initiated data transfer job (API 34+) and expedited job with `dataSync` foreground service (API 29 to 33), progress notification; permissions flow (`READ_MEDIA_*`, partial access, `ACCESS_MEDIA_LOCATION`, `setRequireOriginal`); failing tests `back_up_now_uses_user_initiated_job_on_34`, `partial_access_backs_up_selected_only`, `gps_exif_preserved_with_media_location`.

## 14. Photos app: iOS scheduling (scope `app-photos`)

- [ ] 14.1 Register `BGAppRefreshTask` `dev.stube.photos.refresh` and `BGProcessingTask` `dev.stube.photos.backup` (`Info.plist` `BGTaskSchedulerPermittedIdentifiers`, `UIBackgroundModes` `fetch`, `processing` only), background session event handling; failing tests `info_plist_declares_only_fetch_and_processing`, `background_session_completion_records_result_and_enqueues_next` (engine entry invoked directly), plus manual checklist item `_simulateLaunchForTaskWithIdentifier` for both identifiers.
- [ ] 14.2 `BGContinuedProcessingTask` for "Back up now" on iOS 26 with foreground fallback; session configuration from policy (`allowsExpensiveNetworkAccess`, `allowsConstrainedNetworkAccess`); iCloud originals only when the network policy allows; failing tests `session_config_mirrors_wifi_only_policy`, `icloud_original_waits_on_cellular_with_wifi_only`, `limited_library_backs_up_selected_only`.

## 15. Photos app: onboarding (scope `app-photos`)

Depends on (cross-change): files N-F2 (folder listing with BLAKE3) for "Continue backup".

- [ ] 15.1 Onboarding flow (server, sign-in, permission, device name, policy and start date with counts, skip); failing widget tests `onboarding_completes_to_timeline`, `denied_permission_shows_settings_link`, `skip_backup_still_shows_timeline`.
- [ ] 15.2 "Continue backup of <device>" with ledger rebuild from the folder listing; failing tests `existing_device_folder_offered`, `continue_marks_matching_hashes_done_without_upload`.

## 16. Photos app: backup status, errors and notifications (scope `app-photos`)

- [ ] 16.1 Backup screen (state, item and byte progress, last run, waiting count, failed list, "Retry failed", "Not backed up" view); failing widget tests `uploading_shows_12_of_40`, `failed_items_list_reason_and_retry_requeues`, `waiting_for_wifi_shows_reason`, `not_backed_up_lists_waiting_items`.
- [ ] 16.2 One local notification after 24 h paused for `auth`, `access`, quota or deleted folder; failing tests `auth_pause_notifies_once_after_24h`, `no_notification_for_wifi_wait`.

## 17. stube_photos: timeline (scope `app-photos`)

Requires: search-and-activity group 10 ("Search REST, MCP and discovery")
Depends on (cross-change): photos N-P1 (timeline and changes), N-P2 (renditions).

- [ ] 17.1 Timeline sync target on `SyncEngine` for `photos/asset` and month grouping; failing tests `timeline_groups_by_capture_month`, `module_disabled_shows_turned_off_state`, `timeline_shows_only_api_returned_items`.
- [ ] 17.2 Timeline screen on `StubeMediaGrid` with thumbnail caching and offline banner; failing widget tests `timeline_offline_shows_cached_thumbnails`, `empty_timeline_offers_backup_setup`; integration benchmark `timeline_scroll_60k_no_jank` (frame build p90 under 8 ms on the reference emulator).
- [ ] 17.3 Search screen through core search restricted to `photos/asset`; failing widget test `search_results_render_in_grid` and `search_forbidden_shows_problem`.

## 18. stube_photos: viewer and share (scope `app-photos`)

Depends on (cross-change): photos N-P2 (renditions, Range), N-P4 (share links), N-P5 (asset detail).

- [ ] 18.1 Viewer (pager, zoom with original past 2x, video with Range seeking, info sheet with Files link through object resolution); failing tests `zoom_past_2x_loads_original`, `video_seek_requests_range`, `deleted_while_open_moves_to_next`.
- [ ] 18.2 Share link and "Send copy" through the system share sheet with temp file cleanup; failing tests `share_link_opens_share_sheet_with_url`, `share_forbidden_shows_problem_and_no_sheet`, `share_retry_reuses_idempotency_key`, `send_copy_deletes_temp_file`.

## 19. stube_photos: albums and NativeModule (scope `app-photos`)

Depends on (cross-change): photos N-P3 (albums).

- [ ] 19.1 Albums list, create from selection, rename with `ifMatch`, add/remove, delete; failing tests `create_album_from_selection`, `album_create_retry_creates_one`, `readonly_album_add_shows_forbidden`, `rename_precondition_failed_reloads`.
- [ ] 19.2 `PhotosNativeModule` implementing `NativeModule` (group 20) for id `photos`, with routes `/photos/asset/{id}` and `/photos/album/{id}`; failing tests `photos_module_routes_asset_to_viewer`, `photos_module_contract_range_matches_bridge`.

## 20. stube_module: NativeModule contract (scope `sdk`)

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)"); core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)")
Depends on (cross-change): client-architecture N-CA1 (`ModuleContext` definition and version).

- [ ] 20.1 `NativeModule`, `NativeModuleContext`, `ModuleHostRegistry` selecting native, web or browser per D9; failing tests `compatible_native_module_preferred`, `incompatible_native_falls_back_to_web`, `module_without_ui_offers_browser`.
- [ ] 20.2 `open(globalId)` through object resolution and route matching; failing tests `open_resolves_and_routes_to_owner`, `open_not_found_rejects_and_shows_nothing`.

## 21. stube_module: webview host and bridge (scope `sdk`)

Depends on (cross-change): client-architecture N-CA1 (manifest, import map), N-CA2 (session handoff, CSRF header; amendment A3).

- [ ] 21.1 Host page asset (ES module, no build) mounting a bundle with the bridged `ctx`; browser tests (`dart test -p chrome`, fake channel) `host_mounts_bundle_with_ctx`, `navigate_posts_bridge_message`, `theme_push_updates_ctx`, `unsupported_members_report_unsupported`, and `bridge_covers_module_context_members` against client-architecture's TypeScript declaration file.
- [ ] 21.2 `ModuleWebView`: handoff redemption, same-origin confinement, external and sign-in URLs to the platform browser, per-module permission prompts, contract check, 401 → sign in again, background surface keep-alive; failing tests `handoff_sets_cookie_without_exposing_tokens`, `external_origin_opens_platform_browser`, `oauth_navigation_cancelled_and_sign_in_started`, `camera_request_prompts_per_module`, `newer_contract_shows_needs_newer_app`, `second_background_surface_replaces_first`.

## 22. General app: shell, module index and household switcher (scope `ui`)

- [ ] 22.1 Navigation from `ClientSurface` with refresh on module state events, disabled-module handling, forbidden module list; failing widget tests `three_modules_render_three_destinations`, `disabled_open_module_moves_to_first_with_message`, `module_list_forbidden_restarts_sign_in`.
- [ ] 22.2 Settings with "Modules" index (native or web, version, link base) and household switcher; failing tests `index_lists_web_and_native_modules`, `switch_household_rebuilds_destinations_without_old_cache`.

## 23. General app: links and share intents (scope `ui`)

Depends on (cross-change): client-architecture N-CA3 ("Open in app"), N-CA6 (shared items in `ModuleContext`); optional amendment A2 for app-link builds.

- [ ] 23.1 Link intake (private-use scheme, universal/App Links behind `STUBE_APP_LINK_DOMAINS`, paste and QR) and resolution (origin → account, path → most specific route, else platform browser); failing tests `scheme_link_opens_photo_viewer`, `unknown_origin_offers_add_server`, `unknown_path_opens_browser`, `other_household_object_offers_switch`, `invisible_object_shows_not_found`.
- [ ] 23.2 Android `ACTION_SEND`/`ACTION_SEND_MULTIPLE` for `share_targets` MIME types with upload and module choice; failing tests `pdf_share_uploads_and_opens_files_target`, `no_matching_module_uploads_nothing`, `quota_exceeded_shows_scope_and_stays`.

## 24. Store readiness (scopes `app-photos`, `ui`)

- [ ] 24.1 `PrivacyInfo.xcprivacy` (required-reason APIs), purpose strings, Android permission declarations, `allowBackup` exclusions, account deletion link; failing tests `privacy_manifest_declares_file_timestamp_and_user_defaults_reasons`, `android_backup_rules_exclude_auth_and_db`, `general_app_requests_no_media_permissions`.
- [ ] 24.2 `clients/apps/photos/STORE.md` and `clients/apps/general/STORE.md`: guideline 4.7 checklist mapped to code (D13), Play photo and video permission declaration text, foreground service justification, Data safety answers, review demo account steps; verified by review in the PR.

## 25. Device integration suites and CI (scope `ci`)

- [ ] 25.1 `integration_test` suites against a throwaway server (isolated ports, data dir, database, test accounts via CLI; test `BrowserAuthenticator` drives the password + TOTP form): Photos `backup_seeded_library_lands_in_device_folder`, `reinstall_continues_without_reupload`, `airplane_mode_shows_cached_timeline`; General `files_web_bundle_mounts_and_lists_folder`, `scheme_link_opens_native_photo`.
- [ ] 25.2 CI jobs (SHA-pinned actions) on `clients/**` changes and nightly: iOS Simulator on macOS (seeded with `xcrun simctl addmedia`), Android Emulator on Linux with KVM (seeded with `adb push` and a media scan); verify by a pushed branch that breaks `backup_seeded_library_lands_in_device_folder` and sees both jobs fail.

## 26. Skills and final verification (scopes `ui`, `openspec`)

- [ ] 26.1 Update `.claude/skills/stube-ui/SKILL.md` (packages `stube_module`, `stube_photos`, apps under `clients/apps/`, native module packages, the visuals check) and `.claude/skills/verify` (how the device suites start the throwaway server); update `CLAUDE.md` Layout and Commands.
- [ ] 26.2 Run `make check` and the project `verify` skill; both pass.
