# Tasks

Each group is one PR (< ~500 changed lines). Test names are the failing tests to write first; Dart tests live next to the package they test (`test/` for unit and widget tests, `integration_test/` for device tests). `Requires:` lines cite core changes and the MVP changes' task groups. This change alters no OpenAPI operation (A1 and A2 touch only seeded client data and `/.well-known` files), so no group regenerates the Dart client; groups that need newer server endpoints require the owning change's client regeneration group.

## 1. Workspace and CI for Flutter packages (scopes `ci`, `ui`)

Requires: api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [x] 1.1 Add empty Flutter packages `clients/packages/stube_ui`, `stube_module`, `stube_photos` and apps `clients/apps/photos`, `clients/apps/general` (bundle and application ids `dev.stube.photos`, `dev.stube.general`; iOS 17.4, Android API 29) to the pub workspace with the repository's strict `analysis_options.yaml`; failing tests `app_boots_to_placeholder_screen` in each app.
- [x] 1.2 Extend `make dart-check` with `flutter analyze --fatal-infos` and `flutter test` for Flutter members, keeping `dart test` for pure-Dart packages; prove by pushing a branch with an analyzer info in `stube_ui` and seeing `make check` fail.
- [x] 1.3 Add a `check-dart-visuals` script to `make check` that fails on `Color(`, `Colors.`, `TextStyle(` with literal sizes, and `EdgeInsets` literals outside `stube_ui/lib/src/theme`; failing tests in `scripts/tests/test_check_dart_visuals.py` `test_flags_literal_color_in_app`, `test_allows_theme_mapping`.

## 2. stube_ui: theme from stube_tokens (scope `ui`)

Requires: client-architecture group 2 ("Design tokens: source and generator"); client-architecture group 3 ("Icon registry")

- [x] 2.1 `stube_ui` depends on `stube_tokens`; `StubeTheme.light()`/`dark()` build `ThemeData` from its colour and type roles, plus the `StubeTokens` `ThemeExtension` (spacing, radius, elevation, motion); failing tests `theme_uses_token_primary_for_color_scheme`, `dark_theme_uses_dark_roles`, `tokens_extension_lerps`.
- [x] 2.2 `StubeIcon(name)` rendering `stube_tokens`' `icons.g.dart` SVG sources with `flutter_svg`, with fallback; failing tests `known_icon_name_renders_svg`, `unknown_icon_name_falls_back_to_module_icon`.

## 3. stube_ui: state components (scope `ui`)

- [x] 3.1 `StubeEmptyState`, `StubeLoading`, `StubeOfflineBanner`, `StubeProblemView` (by problem `type`, `title`, `detail`, `trace_id`, `Retry-After`); failing widget tests `problem_view_forbidden_has_no_retry`, `problem_view_rate_limited_enables_retry_after_delay`, `problem_view_shows_trace_id_for_internal`, `offline_banner_announces_to_screen_reader`.
- [x] 3.2 Golden tests for the four components in light and dark at text scale 1.0 and 2.0 (Linux CI only); failing goldens `state_components_light_1x`, `state_components_dark_2x`.

## 4. stube_ui: layout and list components (scope `ui`)

- [x] 4.1 `StubeScaffold` (bottom bar up to 4 plus "More", rail on wide screens), `StubeSettingsTile` set, `StubeProgressRow`, `StubeSheet`; failing widget tests `scaffold_shows_more_after_four_destinations`, `scaffold_uses_rail_above_600dp`, `settings_switch_tile_toggles_and_has_semantics`, `progress_row_reports_value_to_semantics`.
- [x] 4.2 `StubeMediaGrid` (sections with sticky headers, fixed extents, 3/5/7 columns by pinch, selection mode, video badge, ThumbHash placeholder); failing widget tests `grid_builds_only_visible_tiles`, `pinch_changes_column_count`, `selection_announces_selected_state`, `tiles_meet_tap_target_guideline`, `thumbhash_placeholder_shown_until_thumb_loads`.

## 5. stube_core: server registry and discovery (scope `sdk`)

Requires: core-foundation group 13 ("Discovery (`stube`, `clients/packages/stube_core`)")

- [x] 5.1 `ServerRegistry` (add by URL with `https` default, release/debug origin rules, `public_url` switch prompt, persisted servers); failing tests `adds_https_server_from_bare_host`, `release_build_rejects_plain_http`, `debug_build_accepts_emulator_loopback`, `not_a_stube_server_stores_nothing`, `public_url_mismatch_requires_confirmation`.
- [x] 5.2 OIDC metadata fetch and cache from `links.openid-configuration`, refetched from `public_url` after a confirmed switch, accepted only when `issuer` equals `public_url` and the endpoints are same-origin with it; failing tests `metadata_cached_for_cache_control_lifetime`, `missing_openid_link_is_error`, `confirmed_switch_refetches_metadata_and_sends_no_token_request_to_entered_origin`, `cross_origin_token_endpoint_is_refused`, `issuer_differing_from_public_url_is_refused`.

## 6. Identity: per-app redirects and app links (amendment A1, scope `server`)

Requires: identity group 10 ("Client registry and dynamic registration")

- [x] 6.1 Seed `stube-app` with the claimed redirects `https://<app-link domain>/oauth/app-callback/photos` and `…/general`, adding no private-use redirect; failing tests `tests/clients.rs::stube_app_registers_per_app_claimed_redirects`, `tests/clients.rs::stube_app_has_no_per_app_private_use_redirect`, `tests/clients.rs::stube_app_admin_scope_refused_on_per_app_redirect` (`invalid_scope`).
- [x] 6.2 `[identity.app_links]` accepts several apps (one entry per app: Android package and fingerprints, iOS team and bundle id); the Apple association file lists each app only for its own callback path and `assetlinks.json` lists both packages; failing tests `pages::tests::assetlinks_lists_both_apps`, `pages::tests::aasa_maps_each_callback_path_to_one_app`, `config::tests::single_app_section_still_parses`.

## 7. stube_core: browser sign-in with PKCE (scope `sdk`)

Requires: identity group 12 ("Authorization endpoint, prompt and consent"); identity group 13 ("Token endpoint: code, refresh, ID token")

- [x] 7.1 `OAuthClient.authorize` building the request (S256, `state`, `nonce`, `resource`, the app's own claimed `https` redirect path, scopes per app, never `instance:admin`) behind a `BrowserAuthenticator` interface; failing tests `authorize_url_has_s256_challenge_and_resource`, `scopes_include_enabled_module_scopes`, `redirect_is_app_specific_claimed_path`.
- [x] 7.2 Callback handling and code exchange with ID token validation (`jose_plus`); failing tests `mismatched_state_makes_no_token_request`, `wrong_iss_makes_no_token_request`, `id_token_with_wrong_nonce_is_rejected`, `access_denied_stores_nothing`, `cancel_returns_without_error`.
- [x] 7.3 Flutter `BrowserAuthenticator` on `flutter_web_auth_2` (`ASWebAuthenticationSession` with `https` callback, Android Auth Tab with Custom Tabs fallback), Associated Domains entitlement and Android intent filter (`autoVerify`) for the app's own `/oauth/app-callback/<app>` path from the build-time app-link domain (default `stube.58lab.org`), no OAuth scheme registration; failing tests `photos_app_declares_only_its_callback_path_and_no_oauth_scheme` (manifest and entitlements check) and the manual checklist item "passkey and federation sign-in on a device" in `clients/TESTING.md`.

## 8. stube_core: token storage and refresh (scope `sdk`)

Requires: identity group 14 ("Token verifier, revocation, introspection")

- [x] 8.1 `SecretStore` interface with the Flutter keystore implementation (after-first-unlock, device-only, excluded from backups); failing tests `refresh_token_is_never_written_to_shared_preferences`, `access_token_is_not_persisted`.
- [x] 8.2 `TokenManager.refresh` with the per-account file lock, re-read after lock, fsync before use; failing tests `concurrent_isolates_send_one_refresh_request` (two `Isolate.spawn` workers against a fake token endpoint), `lost_refresh_response_keeps_stored_token`, `invalid_grant_marks_account_signed_out`.
[x] 8.3 `stube_api` auth interceptor: refresh once on 401 `unauthenticated` and repeat with the same `Idempotency-Key`; failing tests `expired_token_mutation_retries_with_same_idempotency_key`, `second_401_signs_out`, `step_up_required_starts_max_age_zero_flow`.
- [x] 8.4 `TokenManager.adopt(TokenSet, SignedInAccount, server:)` takes over a finished sign-in for a dedicated app sign-in. The manager is bound at construction (`TokenManager.forAccount(server:, accountId:)`) and derives its key from `accountKeyFor(canonicalOrigin(server), accountId)`; `canonicalOrigin` lowercases scheme and host and drops default port, userinfo, path, query, fragment and trailing slash. Before the lock is taken or anything is touched, `adopt` throws `AdoptRefused(serverMismatch)` when the sign-in's server is not the bound origin, `AdoptRefused(accountMismatch)` when the verified `sub` is not the bound account, and `AdoptRefused(notBound)` when the manager was not created with `forAccount`; no lock file or directory, `SecretStore` write, access token, expiry or household changes. Then, under the account lock `refresh` uses (waiting for another holder; `AdoptRefused(accountLocked)` after `lockTimeout`), it writes only the refresh token to the `SecretStore` under the account's key, keeps the access token and its expiry in memory, sets the household from the account (or the access token's `hh` claim), and does not refresh; a token set with no refresh token throws `AdoptRefused(noRefreshToken)` before the lock. Adds `FileServerStorage` and the token-free `AccountRecord` with `FileAccountStorage`, all written atomically (temp file, fsync, rename); failing tests `adopt_writes_only_refresh_token_to_secret_store`, `adopt_keeps_access_token_in_memory_only`, `adopt_does_not_refresh`, `adopt_without_refresh_token_is_refused_and_writes_nothing`, `adopt_waits_for_account_lock`, `adopt_keeps_accounts_and_servers_isolated`, `adopt_refuses_other_account_subject`, `adopt_refuses_other_server_origin`, `adopt_refuses_a_manager_that_is_not_bound_to_an_account`, `adopt_accepts_matching_pair_with_equivalent_origin`, `canonical_origin_normalises_scheme_host_port_and_path`, `file_server_storage_roundtrip`, `account_record_and_logs_contain_no_secrets`.

- [x] 8.5 Account storage and lock safety for the app sign-in. Locks (`LockFile`) are exclusive-create files whose content records the owner's token, pid, start time and a witness file; the owner holds an OS advisory lock on the witness. Startup recovery (`LockFile.recover`, `TokenManager.recoverLock`, `FileAccountStorage.recoverLock`) removes a lock only when it proves the owner process dead: the pid differs from this process's and the witness can be locked. A lock held by another process, a lock whose pid is this process's (a live isolate cannot be told from a dead one), and a lock with unreadable content or no witness are never cleared; they stay locked and report their age (`LockFileTimeout.age`, `AccountStorageBusy.age`), and a lock left by a dead process that stays unprovable is deleted by hand while the app is closed. Only "already exists" is contention; any other create or write failure is a `LockFileIOError` and a lock file this call created is deleted again. `FileAccountStorage` never overwrites a file it could not read: a missing file is empty, undecodable bytes are moved aside byte for byte (`.corrupt-<time>`, verified) before the file reads as empty, any other read failure is `AccountStorageReadError` and nothing is written, and entries or fields it cannot decode are written back verbatim; failing tests `lock_file_excludes_until_released`, `lock_write_failure_leaves_no_lock_and_is_an_io_error`, `lock_create_failure_other_than_exists_is_not_contention`, `recover_never_clears_the_lock_of_a_live_other_process`, `recover_clears_the_lock_of_a_killed_process`, `recover_never_clears_the_lock_of_a_live_other_isolate`, `recover_leaves_a_lock_it_cannot_prove_dead`, `undecodable_bytes_are_quarantined_byte_for_byte`, `unreadable_account_file_is_a_typed_error_and_untouched`, `entries_it_cannot_decode_survive_upsert_and_remove`, `a_lock_left_by_a_killed_process_is_recovered_at_start`.

- [x] 8.6 Repeat sign-in is one critical section under the account lock (`TokenManager.adoptWith`, `AccountSessions.adopt`): a durable `adopt.pending` marker is written before the new refresh token and removed only after the token and the record (with its non-secret, app-private, backup-excluded `session_id`) are both durable or a rollback succeeded; a failed rollback or a retry that fails again leaves it, and while one exists the stored token's session is unknown, so the replaced token is never revoked. Only a clean prior state with a known different session revokes the replaced token, once, at the discovered `revocation_endpoint` on the server's own origin. A marker that cannot be written is `AdoptFailure.storageUnavailable` with nothing else written; one that cannot be removed after the commit is `SessionAdopted.pendingMarkerLeft` (the account then reads as a pending sign-in until the next commit). Sign-out takes the account lock or does nothing (`SignOutBlocked`, `SignOutResult.blocked`); failing tests `a_same_session_retry_revokes_nothing`, `a_retry_from_another_session_revokes_nothing`, `a_clean_prior_state_with_another_session_revokes_once`, `failed_retries_keep_the_marker_and_revoke_nothing`, `a_marker_that_cannot_be_removed_after_the_commit_is_reported`, `begin_failure_writes_no_secret_and_keeps_the_prior_state`, `sign_out_while_the_lock_is_held_keeps_everything`, `sign_out_when_the_lock_cannot_be_taken_keeps_everything`.

- [x] 8.7 `AccountSessions.restore` reads and reports; it never deletes or infers. It validates each record's server, issuer and token endpoint origin before building a manager or reading any credential (`issuerMismatch`, `endpointMismatch`), reads the accounts file first and releases it, then takes each account lock briefly (lock order: account lock, then accounts-file lock) to check the `adopt.pending` marker (`unavailable(pendingAdopt)`, secret not read), the refresh token's presence and the record again, so a sign-in or a refresh in progress is waited for and its token is never seen without its record. A missing token is signed out with record and folder kept; a keystore, lock or file failure is a typed reason; no orphan sweep and no record-without-secret deletion; locks are removed only by owner-proven `recoverLock`. Failing tests `restore_waits_for_a_sign_in_and_sees_it_whole`, `restore_waits_for_a_rolled_back_sign_in_and_sees_the_prior`, `restore_waits_for_a_refresh_and_keeps_its_rotation`, `a_crash_between_token_and_record_is_pending_and_untouched`, `a_rollback_failure_is_pending_after_a_restart`, `a_missing_secret_is_signed_out_and_keeps_record_and_folder`, `a_keystore_read_failure_is_typed_and_deletes_nothing`, `invalid_issuer_reads_no_secret_and_deletes_nothing`, `invalid_token_endpoint_reads_no_secret_and_deletes_nothing`, `a_corrupt_accounts_file_then_a_restart_deletes_nothing`, `another_process_holding_the_account_lock_is_never_cleared`, `a_lock_held_in_this_process_is_never_cleared`, `no_secret_reaches_restore_results_files_or_logs`.

## 9. stube_core: household switching and sign-out (scope `sdk`)

Requires: identity group 17 ("Token exchange and service accounts"); identity group 21 ("`/api/v1/me` endpoints")

[x] 9.1 `switchHousehold` by token exchange under the refresh lock; caches keyed by (server, account, household); failing tests `switch_exchanges_refresh_token_with_household`, `switch_to_left_household_keeps_current`, `caches_are_isolated_per_household`.
[x] 9.2 `signOut` (revoke best effort, delete secret, clear webview cookies and cancel scheduled work via registered hooks, keep ledger, confirm before deleting caches); failing tests `sign_out_offline_deletes_secret`, `sign_out_invokes_backup_cancel_and_webview_clear_hooks`, `sign_out_keeps_backup_ledger`.
[x] 9.3 `AccountSessions.signOut(session)` signs an account out, once the person confirmed it, under the account lock held from before the secret changes until the cleanup ends (lock order: account lock, then accounts-file lock): revoke best effort at the discovered `revocation_endpoint` only when it is on the server's own origin, delete the secret, remove only that account's record, delete only that account's `session-cache/` folder, then run the account-scoped `AccountSignOutHooks` (each gets the signed-out account's `AccountRecord`, must affect only that account, runs once under the lock in its own guard and changes no outcome). The account folder, its `durable/` folder (the future backup ledger and device name, keyed by server and account, never by whether a record exists) and unknown files are never deleted, so signing in again finds them. A lock that is held or cannot be proven is `AccountSignOutBlocked` and changes nothing, with no fallback; a failure partway is `AccountSignOutPartial(secret|revokedSecret|record|cache)`: `secret` when the token could not be read, or was not revoked and could not be deleted (still possibly live); `revokedSecret` when it was revoked but could not be deleted (the access token in memory is forgotten at once, and the next refresh gets `invalid_grant` and signs the account out; a token that was not revoked keeps its session so the person can retry); it stops there, and restore reads an account without a secret as signed out. A refresh the server refuses with `invalid_grant` deletes the secret and calls `onRevoked`, keeping the record and folder; a callback that throws changes nothing, and when the keystore cannot delete on `invalid_grant` (refresh or `switchHousehold`) the memory is still cleared, the app is still told once, the lock is released, the documented failure is returned and the stored token is retried next time. Hooks run with the account lock held and must not take that account's lock. Failing tests `sign_out_removes_only_that_accounts_secret_record_and_cache`, `sign_out_leaves_durable_and_unrelated_files_byte_identical`, `sign_out_runs_only_that_accounts_hooks_and_keeps_the_other`, `sign_out_revokes_only_at_the_servers_own_endpoint`, `sign_out_blocked_by_the_account_lock_changes_nothing`, `sign_out_with_an_unprovable_lock_is_blocked_and_changes_nothing`, `sign_out_that_cannot_delete_the_secret_is_partial_and_keeps_all`, `sign_out_reads_the_secret_states_apart`, `sign_out_that_cannot_remove_the_record_is_partial_and_restores_signed_out`, `sign_out_that_cannot_delete_the_cache_is_partial_and_keeps_durable`, `a_hook_that_throws_does_not_change_the_outcome`, `adopt_during_sign_out_waits_and_its_state_survives_the_tail`, `adopt_during_the_record_cleanup_is_refused_until_it_ends`, `adopt_during_the_hooks_is_refused_and_its_work_survives`, `a_revoked_session_signs_out_and_keeps_the_record_and_folder`, `an_on_revoked_callback_that_throws_changes_nothing`, `revoked_refresh_with_a_failing_keystore_delete_forgets_memory`, `revoked_refresh_with_a_failing_keystore_delete_and_a_throwing_callback_forgets_memory`, `revoked_switchHousehold_with_a_failing_keystore_delete_forgets_memory`, `revoked_switchHousehold_with_a_failing_keystore_delete_and_a_throwing_callback_forgets_memory`, `a_hook_that_takes_the_same_accounts_lock_cannot_hang_sign_out`, `a_revoked_secret_that_cannot_be_deleted_forgets_the_memory`, `a_not_revoked_secret_that_cannot_be_deleted_keeps_the_memory`, `sign_out_writes_no_secret_to_any_file_or_message`.

## 10. stube_core: local store and changes sync (scope `sdk`)

Requires: api-gateway group 12 ("Changes (scope `server`)"); jobs-and-events group 19 ("Dart client"); files group 13 ("Changes sync")

- [ ] 10.1 drift database per (server, account) with `sync_state`, `etag_state`, `event_position`, `object_cache`, `media_cache` (D5) and newer-schema reset; failing tests `schema_v1_creates_tables`, `newer_user_version_resets_cache_db`.
- [ ] 10.2 `ChangesTarget` full and incremental sync against a fake server implementing RFC 8620 `/changes` semantics; failing tests `state_stored_with_applied_changes_in_one_transaction`, `killed_after_first_page_resumes_from_its_state`, `destroyed_ids_deleted_locally`, `full_sync_resumes_at_interrupted_page`.
- [ ] 10.3 Error paths and triggers: 410 full resync with deletion of unseen rows, 404 removal, 403 "No access", `EventStream` `state` coalescing (1 s) and `reset`, one stream shared with hosted modules; failing tests `cannot_calculate_changes_runs_full_resync`, `not_found_removes_collection`, `forbidden_marks_no_access_without_delete`, `state_events_coalesce_within_one_second`, `reset_resyncs_all_registered`.

## 11. stube_core: bucket-ETag sync, media cache and connectivity (scope `sdk`)

Requires: photos group 12 ("Timeline buckets"); photos group 13 ("Albums")

- [ ] 11.1 `BucketEtagTarget` (list `If-None-Match`, per-bucket etag diff, month replacement in one transaction, removed months, album list and contents revalidation, refetch without `ETag`); failing tests `bucket_list_304_fetches_nothing`, `changed_bucket_etag_fetches_only_that_bucket`, `missing_month_removed_locally`, `album_without_etag_refetched`, `photos_state_event_revalidates_bucket_list`, `bucket_list_forbidden_keeps_cache`.
- [ ] 11.2 `MediaCache` (LRU, pinned recent thumbnails, configurable limit, `?v=` immutable entries) and `Connectivity` (network errors only); failing tests `evicts_lru_unpinned_until_below_limit`, `server_error_is_not_offline`.

## 12. Photos app: backup ledger, scan and hashing (scope `app-photos`)

Requires: blob-storage group 16 ("OpenAPI and Dart client")

- [x] 12.1a `BackupLedger` (D6 schema v1 on drift, one database per server and account; runs belong to the ledger, one device per install) and its `UploadStateStore` adapter for blob-storage 16.2's uploader; failing tests `schema_v1_creates_device_asset_run`, `status_check_rejects_unknown_values`, `newer_ledger_schema_is_refused`, `device_for_another_account_is_refused`, `reopening_a_ledger_of_another_account_is_refused`, `reopening_a_ledger_of_the_same_account_keeps_its_devices`, `asset_write_for_an_unknown_device_is_refused`, `asset_write_after_reopen_uses_the_same_guard`, `ledger_errors_name_no_server_account_or_device`, `new_or_modified_asset_becomes_pending`, `unchanged_done_asset_is_not_touched`, `modified_asset_clears_upload_identity_and_keeps_file_link`, `done_clears_the_upload_identity`, `failure_then_rehash_requires_a_fresh_hash_before_uploading`, `rehash_with_changed_content_invalidates_the_stored_upload`, `rehash_with_identical_content_keeps_the_stored_upload`, `crash_mid_hashing_cannot_reuse_the_old_hash`, `recording_a_hash_outside_hashing_is_refused`, `duplicate_device_insert_names_no_identifier`, `transitions_count_attempts_and_keep_a_problem_code`, `run_records_counts_and_stop_reason`, `upload_state_round_trips_through_the_ledger`, `clear_removes_only_the_upload_columns`, `save_for_an_unknown_asset_fails`, `save_without_a_fresh_hash_fails`, `save_contradicting_the_fresh_hash_fails`, `identity_is_saved_with_the_upload_state`, `identical_rehash_resumes_the_saved_upload`, `changed_rehash_loads_nothing`, `load_ignores_an_upload_made_for_other_content`, `ledger_read_failures_name_no_identifier`, `load_for_an_unknown_device_fails`, `a_late_save_after_done_writes_nothing`, `a_late_save_after_skip_writes_nothing`, `a_late_save_after_a_rescan_writes_nothing`, `opening_a_broken_ledger_names_no_identifier`, `registering_a_device_on_a_broken_ledger_names_no_identifier`, `driver_failures_expose_only_the_cause_type`, `load_after_modification_returns_nothing`, `item_key_codec_round_trips_and_rejects_malformed`, `behaves_like_the_in_memory_store`.
- [ ] 12.1b `LibrarySource` on `photo_manager` with resources (original, Live Photo video, RAW+JPEG, edited rendition naming); failing tests `live_photo_yields_heic_and_mov`, `edited_after_backup_yields_dated_edited_name`, `unchanged_done_asset_is_not_read`. Pure Dart half (the `LibrarySource` contract, resource mapping, dated edited names, the scan driver, and the ledger's content identity `file_blake3`/`file_size`) is traced to `live_photo_yields_heic_and_mov`, `raw_plus_jpeg_yields_photo_and_alternate`, `a_plain_photo_and_a_video_yield_one_resource_each`, `edited_name_uses_the_local_date_at_edit_time`, `edited_name_handles_fractional_offsets`, `edited_name_keeps_the_original_stem_and_the_rendition_extension`, `file_blake3_set_at_done_and_kept_on_modification`, `unchanged_done_asset_is_not_read`, `scan_enumerates_newest_first`, `denied_access_scans_nothing_and_writes_nothing`, `limited_access_scans_only_selected_items_and_reports_count`, `narrowed_access_keeps_ledger_rows`, `scan_adds_no_ledger_reads_beyond_record_scan`, `library_errors_name_no_local_id_or_file_name`, `a_mid_stream_failure_names_no_local_id_or_file_name`, `ledger_refusals_pass_through_the_scan_unchanged`, `edited_after_backup_yields_dated_edited_name`, `edited_state_survives_a_late_batch_failure_and_retry`, `edited_state_survives_a_reopen_before_upload`, `metadata_only_change_is_already_backed_up`, `unchanged_alternate_of_an_edited_asset_is_already_backed_up`, `unchanged_paired_video_of_an_edited_asset_is_already_backed_up`, `edited_name_never_stacks_on_a_previous_edited_name`, `same_day_edits_get_the_same_name`, `same_content_rehash_keeps_the_link_without_relinking`, `keep_link_refused_when_content_differs`, `keep_link_refused_without_a_prior_link`, `keep_link_refused_outside_hashing`. The scan only records; whether a changed resource is an edit is decided after rehashing by `uploadPlanFor` from content, and `keepLinkedFile` finishes an unchanged-content resource without relinking. Still open: the `photo_manager` adapter, the native permission declarations and device proof. Pending engine order (no code yet): `recordHash`, `uploadPlanFor`; equal content then `keepLinkedFile`; different content then `markUploading` before the uploader (the ledger refuses `saveUploadState` in any other status), the uploader, `markLinking`, `POST /files` with `on_conflict: "fail"` under the edited name; on a 409 name-conflict compare `existing`'s blake3: equal then `markDone` with the existing file, different then repeat with `on_conflict: "rename"` under a new idempotency key and `markDone`.
- [ ] 12.2 BLAKE3 hashing into a temp file with free-space guard (no SHA-256 anywhere); benchmark integration test `hash_100mb_under_3s` on the reference emulator profile (if it misses the goal, an FFI BLAKE3 replaces the hasher behind the same interface in this group); failing tests `low_free_space_marks_item_waiting`, `temp_file_deleted_after_done`, `upload_sends_no_repr_digest`.

## 13. Photos app: dedupe, upload and link (scope `app-photos`)

Requires: blob-storage group 7 ("Check before upload"); blob-storage group 10 ("Resumable uploads: completion and quotas"); files group 7 ("Listing, stat and folder creation REST", with `blake3` on file items per reconciliation F32); files group 8 ("Create and replace files from uploads"); files group 10 ("Rename, move and copy")

- [ ] 13.1 Spike: `background_downloader` upload task with `PATCH`, custom headers and a file body from an offset on iOS 17.4 and 26 simulators; failing integration test `background_patch_upload_sends_upload_offset`. If it fails, add a Swift `URLSession` plugin in this group instead.
- [ ] 13.2 Planner pipeline check → create → append → link with ledger-stored upload URL and `Idempotency-Key`; failing tests against a fake server `present_hash_links_without_upload`, `creation_retry_reuses_key_and_location`, `mismatching_offset_heads_and_resumes`, `killed_mid_append_resumes_same_upload`, `digest_mismatch_retries_once_then_fails`, `expired_upload_starts_new_one`.
- [ ] 13.3 `FilesTarget`: `POST /folders {space: "home", path: "Photos/<device name>", ensure: true}`, `POST /files` with `on_conflict: "fail"`, same-`blake3` `existing` recorded, different content retried with `rename`, 404 folder pause, 403 access pause, device rename by id; failing tests `link_lost_response_replays_stored_response`, `name_conflict_same_blake3_records_existing`, `name_conflict_other_content_renames`, `deleted_device_folder_pauses_backup`, `forbidden_link_pauses_with_access_reason`, `rename_device_renames_folder`.

## 14. Photos app: policies, limits and run lock (scope `app-photos`)

- [ ] 14.1 `BackupPolicy` evaluation (network classes incl. metered and Low Data Mode, roaming, battery saver, charging, videos) and explicit-run override; failing tests `wifi_only_waits_on_cellular`, `cellular_photos_only_defers_videos`, `metered_wifi_counts_as_cellular`, `battery_saver_stops_after_current_request`, `explicit_run_ignores_battery_saver_not_network`.
- [ ] 14.2 Problem handling per D17 (507 pause with scope and 6 h recheck, 413 skip, 429/503 `Retry-After`, backoff with jitter) and the cross-isolate run lock with transfer limits; failing tests `insufficient_storage_pauses_with_scope`, `payload_too_large_skips_item`, `rate_limited_waits_retry_after`, `second_run_exits_when_locked`, `cellular_limits_to_one_transfer`.

## 15. Photos app: Android scheduling (scope `app-photos`)

- [ ] 15.1 WorkManager periodic work with policy constraints, MediaStore content-URI trigger, stop handling; failing instrumented tests (`WorkManagerTestInitHelper`) `periodic_work_has_unmetered_constraint_for_wifi_only`, `content_trigger_enqueues_run`, `stopped_run_abandons_current_request`.
- [ ] 15.2 User-initiated data transfer job (API 34+) and expedited job with `dataSync` foreground service (API 29 to 33), progress notification; permissions flow (`READ_MEDIA_*`, partial access, `ACCESS_MEDIA_LOCATION`, `setRequireOriginal`); failing tests `back_up_now_uses_user_initiated_job_on_34`, `partial_access_backs_up_selected_only`, `gps_exif_preserved_with_media_location`.

## 16. Photos app: iOS scheduling (scope `app-photos`)

- [ ] 16.1 Register `BGAppRefreshTask` `dev.stube.photos.refresh` and `BGProcessingTask` `dev.stube.photos.backup` (`Info.plist` `BGTaskSchedulerPermittedIdentifiers`, `UIBackgroundModes` `fetch`, `processing` only), background session event handling; failing tests `info_plist_declares_only_fetch_and_processing`, `background_session_completion_records_result_and_enqueues_next` (engine entry invoked directly), plus manual checklist item `_simulateLaunchForTaskWithIdentifier` for both identifiers.
- [ ] 16.2 `BGContinuedProcessingTask` for "Back up now" on iOS 26 with foreground fallback; session configuration from policy (`allowsExpensiveNetworkAccess`, `allowsConstrainedNetworkAccess`); iCloud originals only when the network policy allows; failing tests `session_config_mirrors_wifi_only_policy`, `icloud_original_waits_on_cellular_with_wifi_only`, `limited_library_backs_up_selected_only`.

## 17. Photos app: onboarding (scope `app-photos`)

Requires: files group 7 ("Listing, stat and folder creation REST", with `blake3` on file items per reconciliation F32)

- [ ] 17.1 Onboarding flow (server, sign-in, permission, device name, policy and start date with counts, skip); failing widget tests `onboarding_completes_to_timeline`, `denied_permission_shows_settings_link`, `skip_backup_still_shows_timeline`.
- [ ] 17.2 "Continue backup of <device>" listing the subfolders of `Photos` in the home space and rebuilding the ledger from the chosen folder's `blake3` values; failing tests `existing_device_folder_offered`, `continue_marks_matching_hashes_done_without_upload`.

## 18. Photos app: backup status, errors and notifications (scope `app-photos`)

Requires: photos group 16 ("Search source, facade and status")

- [ ] 18.1 Backup screen (state, item and byte progress, last run, waiting count, "Processing on the server" from `GET /api/photos/v1/status`, failed list, "Retry failed", "Not backed up" view); failing widget tests `uploading_shows_12_of_40`, `failed_items_list_reason_and_retry_requeues`, `waiting_for_wifi_shows_reason`, `not_backed_up_lists_waiting_items`.
- [ ] 18.2 One local notification after 24 h paused for `auth`, `access`, quota or deleted folder; failing tests `auth_pause_notifies_once_after_24h`, `no_notification_for_wifi_wait`.

## 19. stube_photos: timeline and search (scope `app-photos`)

Requires: photos group 10 ("Asset reads, originals and lookup"); photos group 12 ("Timeline buckets"); photos group 20 ("OpenAPI and Dart client (scopes `photos`, `sdk`)"); search-and-activity group 10 ("Search REST, MCP and discovery")

- [ ] 19.1 Timeline on the `BucketEtagTarget` with month layout from bucket `count`, buckets loaded within one viewport (at most 3 in flight), module-disabled state; failing tests `timeline_lays_out_months_from_counts`, `module_disabled_shows_turned_off_state`, `timeline_shows_only_bucket_items`.
- [ ] 19.2 Timeline screen on `StubeMediaGrid` with `?v=` thumbnail caching and offline banner; failing widget tests `timeline_offline_shows_cached_thumbnails`, `empty_timeline_offers_backup_setup`; integration benchmark `timeline_scroll_60k_no_jank` (frame build p90 under 8 ms on the reference emulator).
- [ ] 19.3 Search screen through core search restricted to `photos/asset`; failing widget tests `search_results_render_in_grid`, `search_forbidden_shows_problem`.

## 20. stube_photos: viewer and share (scope `app-photos`)

Requires: photos group 10 ("Asset reads, originals and lookup"); authorization group 11 ("Share links: create, list, revoke")
Requires: photos group 13 ("Albums")

- [ ] 20.1 Viewer (pager, zoom with original past 2x, video and Live Photo motion with Range seeking, info sheet with the Files link from `source.file` through object resolution); failing tests `zoom_past_2x_loads_original`, `video_seek_requests_range`, `deleted_while_open_moves_to_next`.
- [ ] 20.2 Share links with `POST /api/v1/share-links` on an album or a single asset, and "Send copy" through the system share sheet with temp file cleanup; failing tests `share_album_link_opens_share_sheet_with_url`, `share_single_asset_creates_viewer_link`, `share_forbidden_shows_problem_and_no_sheet`, `share_retry_reuses_idempotency_key`, `send_copy_deletes_temp_file`.

## 21. stube_photos: albums and NativeModule (scope `app-photos`)

Requires: photos group 13 ("Albums"); photos group 17 ("Object resolution, client surface, settings and membership cleanup")

- [ ] 21.1 Albums list, create from selection, rename with `ifMatch`, add/remove, delete; failing tests `create_album_from_selection`, `album_create_retry_creates_one`, `readonly_album_add_shows_forbidden`, `rename_precondition_failed_reloads`.
- [ ] 21.2 `PhotosNativeModule` implementing `NativeModule` (group 22) for id `photos`, handling module-relative routes `/asset/{id}` and `/album/{id}` of the module-qualified surface routes; failing tests `photos_module_routes_asset_to_viewer`, `photos_module_contract_range_matches_bridge`.

## 22. stube_module: NativeModule contract (scope `sdk`)

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)"); core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"); client-architecture group 4 ("`@stube/sdk`: contract and helpers"); client-architecture group 10 ("UI manifest endpoint")

- [ ] 22.1 `NativeModule`, `NativeModuleContext` with every web contract member (string `contractVersion`, `session`, `events`, `objects`, `dnd`, `background`, `progress`, `toast`, `openModule`, `window`, `route`, `intent`, `disposed`), `ModuleHostRegistry` selecting native, web or browser per D9; failing tests `native_context_covers_module_context_members`, `compatible_native_module_preferred`, `incompatible_native_falls_back_to_web`, `bundle_null_offers_browser`.
- [ ] 22.2 `objects.open` through object resolution and `open_with` matching, `/app` prefix mapping between module-qualified routes and module-relative paths; failing tests `open_resolves_and_routes_to_owner`, `open_not_found_rejects_and_shows_nothing`, `navigate_maps_module_relative_to_app_route`.

## 23. Identity: deep-link paths in the Apple association file (amendment A2, scope `server`)

Requires: identity group 10 ("Client registry and dynamic registration")

- [ ] 23.1 `[identity.app_links] deep_links = true` adds `/app/*` to the General app's entry in `/.well-known/apple-app-site-association`; absent or `false` leaves the files unchanged; failing tests `pages::tests::aasa_lists_app_paths_for_general_when_deep_links_on`, `pages::tests::aasa_unchanged_without_deep_links`, `pages::tests::assetlinks_unchanged_by_deep_links`.

## 24. stube_module: webview host, handoff and bridge (scope `sdk`)

Requires: client-architecture group 10 ("UI manifest endpoint"); client-architecture group 14 ("Gateway: web-session authentication and CSRF"); client-architecture group 17 ("Shell implementation of `ModuleContext`"); client-architecture group 24 ("Drag and drop and Send to"); client-architecture group 25 ("Background surfaces and mini-player host")
Requires: client-architecture group 39 ("Webview session handoff")

- [ ] 24.1 Host page asset (ES modules, no build) installing the manifest's import map, carrying the CSP meta derived from the shell's policy, and mounting a bundle or a `backgrounds` entry with the bridged `ctx`; browser tests (`dart test -p chrome`, fake channel) `host_page_csp_matches_shell_policy`, `host_mounts_bundle_with_ctx`, `navigate_posts_module_relative_route`, `theme_change_calls_callbacks`, `only_draggable_and_drop_target_unsupported`, and `bridge_covers_module_context_members` against `@stube/sdk`'s declaration file.
- [ ] 24.2 `ModuleWebView` handoff: `POST /bff/handoff`, load `GET /bff/handoff?code&return_to`, retry with a new code on failure, 401 → "Sign in again"; failing tests `handoff_sets_cookie_without_exposing_tokens`, `reused_code_requests_new_code`, `revoked_app_family_ends_webview_session`.
- [ ] 24.3 Confinement and bridge services: same-origin only, external and sign-in URLs (incl. `/bff/login`) to the platform browser, per-module permission prompts, contract range check, `events.subscribe` from the app's stream, native "Send to…" for `dnd.offer`, `progress` rendered as native progress rows (one per module and task id, kept after leaving the module, removed on `null`), one background surface webview; failing tests `bridge_progress_shows_and_clears_task`, `external_origin_opens_platform_browser`, `oauth_navigation_cancelled_and_sign_in_started`, `camera_request_prompts_per_module`, `newer_contract_shows_needs_newer_app`, `events_subscribe_uses_app_stream`, `offer_lists_accepting_modules`, `second_background_surface_stops_first`.

## 25. General app: shell, module index and household switcher (scope `ui`)

- [ ] 25.1 Navigation from `ClientSurface` sorted by name, with refresh on module state events, disabled-module handling, forbidden module list; failing widget tests `three_modules_render_three_destinations_by_name`, `disabled_open_module_moves_to_first_with_message`, `module_list_forbidden_restarts_sign_in`.
- [ ] 25.2 Settings with "Modules" index (native or web, version, `/app/<module>` link base) and household switcher; failing tests `index_lists_web_and_native_modules`, `switch_household_rebuilds_destinations_without_old_cache`.

## 26. General app: links and share intents (scope `ui`)

Requires: client-architecture group 21 ("Desktop persistence, deep links and update detection"); client-architecture group 29 ("Core amendments for settings schemas and deep links")

- [ ] 26.1 Link intake (private-use scheme, universal links behind the build-time app-link domain with `/app/*`, paste and share of URLs) and resolution (origin → account, `/app` prefix, most specific module-qualified route, else platform browser); failing tests `scheme_link_to_app_url_opens_photo_viewer`, `unknown_origin_offers_add_server`, `system_and_unknown_paths_open_browser`, `other_household_object_offers_switch`, `invisible_object_shows_not_found`.
- [ ] 26.2 Android `ACTION_SEND`/`ACTION_SEND_MULTIPLE` for `share_targets` MIME types with upload, module choice and `intent = {kind: "share", files}`; failing tests `pdf_share_uploads_and_opens_files_with_share_intent`, `no_matching_module_uploads_nothing`, `quota_exceeded_shows_scope_and_stays`.

## 27. Store readiness without release (scopes `app-photos`, `ui`)

- [ ] 27.1 `PrivacyInfo.xcprivacy` (required-reason APIs), purpose strings, Android permission declarations, `allowBackup` exclusions (the app-private account storage, `accounts.json` and `accounts/<key>/`, is excluded from backups and iOS-excluded too: it holds each account's non-secret session id, which stays on the device), account deletion link; failing tests `privacy_manifest_declares_file_timestamp_and_user_defaults_reasons`, `android_backup_rules_exclude_auth_and_db`, `general_app_requests_no_media_permissions`.
- [ ] 27.2 `clients/apps/photos/STORE.md` and `clients/apps/general/STORE.md`: guideline 4.7 checklist mapped to code (D13), Play photo and video permission declaration text, foreground service justification, Data safety answers, review demo account steps, for whoever submits a release later (signing and store release are a non-goal of the MVP); verified by review in the PR.

## 28. Device integration suites, CI and build artifacts (scope `ci`)

- [ ] 28.1 `integration_test` suites against a throwaway server (isolated ports, data dir, database, test accounts via CLI; test `BrowserAuthenticator` drives the password + TOTP form): Photos `backup_seeded_library_lands_in_device_folder`, `reinstall_continues_without_reupload`, `airplane_mode_shows_cached_timeline`; General `files_web_bundle_mounts_and_lists_folder`, `host_page_requests_pass_csrf_rule`, `scheme_link_opens_native_photo`.
- [ ] 28.2 CI jobs (SHA-pinned actions) on `clients/**` changes and nightly: iOS Simulator on macOS (seeded with `xcrun simctl addmedia`), Android Emulator on Linux with KVM (seeded with `adb push` and a media scan); verify by a pushed branch that breaks `backup_seeded_library_lands_in_device_folder` and sees both jobs fail.
- [ ] 28.3 Nightly and tag builds upload unsigned Android APKs and iOS simulator builds of both apps as CI artifacts (reconciliation F36); verify by downloading the artifacts from a run and installing them on an emulator and a simulator.

## 29. Skills and final verification (scopes `ui`, `openspec`)

- [ ] 29.1 Update `.claude/skills/stube-ui/SKILL.md` (packages `stube_module`, `stube_photos`, apps under `clients/apps/`, native module packages, `stube_tokens`, the visuals check) and `.claude/skills/verify` (how the device suites start the throwaway server); update `CLAUDE.md` Layout and Commands.
- [ ] 29.2 Run `make check` and the project `verify` skill; both pass.

## 30. Shared iPad layout and input (scope `ui`)

Requires: mobile-apps group 4 ("stube_ui: layout and list components (scope `ui`)").

- [ ] 30.1 Keep the content and navigation state stable as `StubeScaffold` changes the bar or rail based on available width. Prove with `same_ipad_window_crossing_breakpoint_keeps_route_focus_and_back_stack` and `compact_iphone_keeps_more_navigation`.
- [ ] 30.2 Use shared focus, keyboard, and pointer handling across layouts. Prove with `escape_restores_focus_after_resize`, `primary_actions_work_without_hover`, and `adaptive_layout_at_200_percent_text_keeps_visible_controls`.

## 31. iPad Files browser and operations (scope `ui`)

Requires: mobile-apps group 24 ("stube_module: webview host, handoff and bridge (scope `sdk`)"); mobile-apps group 25 ("General app: shell, module index and household switcher (scope `ui`)"); mobile-apps group 30 ("Shared iPad layout and input (scope `ui`)").
Requires: files group 28 ("Web UI: bundle, views and live updates"); files group 29 ("Web UI: upload, drag and drop, keyboard"); files group 30 ("Web UI: open-with, sharing, link mode, phone layout").

- [ ] 31.1 Reflow the existing Files browser and details without remounting its webview. Prove with `files_resize_keeps_folder_selection_and_scroll` and `files_compact_details_returns_to_same_folder`.
- [ ] 31.2 Exercise the browser's existing file actions with touch, keyboard, and pointer access. Prove with `files_resize_preserves_upload_and_move_retry_key` and `files_read_only_selection_cannot_move`.

## 32. iPad Photos grid and viewer (scope `app-photos`)

Requires: mobile-apps group 19 ("stube_photos: timeline and search (scope `app-photos`)"); mobile-apps group 20 ("stube_photos: viewer and share (scope `app-photos`)"); mobile-apps group 21 ("stube_photos: albums and NativeModule (scope `app-photos`)"); mobile-apps group 30 ("Shared iPad layout and input (scope `ui`)").

- [ ] 32.1 Adapt the shared Photos grid and viewer in both hosts. Prove with `photos_resize_keeps_selection_asset_zoom_and_video_position`, `photos_voiceover_announces_selection_count`, and `photos_resize_drops_asset_after_access_loss`.

## 33. iPad Music library and Now Playing (scope `music`)

Requires: mobile-apps group 24 ("stube_module: webview host, handoff and bridge (scope `sdk`)"); mobile-apps group 25 ("General app: shell, module index and household switcher (scope `ui`)"); mobile-apps group 30 ("Shared iPad layout and input (scope `ui`)").
Requires: music group 26 ("Web UI: bundle and library views"); music group 27 ("Web UI: player, queue and mini-player background surface").

- [ ] 33.1 Reflow the hosted library, Now Playing, and queue on the existing background player. Prove with `music_resize_and_switch_to_files_keep_one_player_and_queue` and `music_resize_never_restores_denied_track`.

## 34. Unsigned iPad and iPhone acceptance (scope `ci`)

Requires: mobile-apps group 28 ("Device integration suites, CI and build artifacts (scope `ci`)"); mobile-apps group 31 ("iPad Files browser and operations (scope `ui`)"); mobile-apps group 32 ("iPad Photos grid and viewer (scope `app-photos`)"); mobile-apps group 33 ("iPad Music library and Now Playing (scope `music`)").

- [ ] 34.1 Extend the macOS simulator suite with General and Photos against the disposable server. On iPad, verify `ipad_wide_files_details_photos_viewer_and_music_controls`, `ipad_compact_actions_and_back_navigation`, and `ipad_resize_retains_selection_and_playback`. Cover the compact workflows on iPhone with `iphone_compact_mobile_workflows_regression`. Run the resize scenarios in Split View or resizable windows on supported iPadOS. Record manual VoiceOver and pointer checks where CI cannot automate them.
- [ ] 34.2 Agree the unsigned target and runtime matrix with the mobile CI, Music, and Fastlane owners. Verify `ios_simulator_matrix_runs_without_signing_credentials` for General and Photos. The Music owner adds dedicated-target coverage when that target exists, using the same unsigned setup and a shared-session check for its library and Now Playing. Keep signed archives with the Fastlane owner.
- [ ] 34.3 Update the project `ui-components`, `stube-ui`, and `verify` skills with the shared layout and simulator checks. Run `make check` and the project `verify` skill and record the iPad and iPhone evidence from 34.1.

## 35. Photos app: servers, accounts and sign-in (scope `app-photos`)

Requires: mobile-apps groups 5, 7–9.

Each landed item names its pull request and the tests that prove it on `main`, under `clients/apps/photos/test/`. This group covers servers, accounts and the sign-in half of 17.1 (it builds on the server registry, browser sign-in, token storage and `AccountSessions` of groups 5, 7, 8 and 9); 17.1 stays open because onboarding still lacks the photo permission, the device name, the policy and start date with counts, and the "continue backup" choice (17.2), and no onboarding flow exists yet.

- [x] 35.1 Find your server: the address field, its refusals and the connected server (#656, #657); `server_connect_screen_test.dart` `empty_field_disables_connect`, `field_is_labelled_for_url_entry_and_autofill`, `shows_the_origin_and_name_and_offers_sign_in`, `a_double_tap_sends_one_request`.
- [x] 35.2 The app's folder is kept out of backups before anything is built on it (#666); `app_storage_test.dart` `dart_excludes_before_anything_can_be_built_on_the_folder`, `backup_exclusion_test.dart` `manifest_declares_both_backup_rule_files_and_keeps_backup_off`.
- [x] 35.3 Restore on launch and route by tier, with a way out of every refusal (#669, #671, #677); `app_root_restore_test.dart` `a_live_session_beats_everything_else`, `busy_or_unreadable_storage_beats_a_sign_in`, `a_refused_launch_checks_once_and_does_not_retry_on_its_own`; `app_root_unchecked_test.dart` `offers_both_ways_out_from_the_first_render`.
- [x] 35.4 Ask before following a saved server to a new address, refuse unsafe moves, and name only the canonical origin when a server cannot be saved (#678, #681, #713, #715); `app_root_switch_test.dart` `asks_before_going_anywhere_and_shows_both_addresses`, `keeping_the_old_one_saves_and_contacts_nothing`, `a_release_build_never_offers_a_cleartext_address`; `server_connect_screen_test.dart` `a_server_this_phone_cannot_save_says_so_and_leaks_nothing`, `a_switch_that_cannot_be_saved_names_only_the_new_origin`.
- [x] 35.5 `selection.json` and the routing that reads it (#686, #688, #693); `account_selection_test.dart` `select_writes_the_account_and_no_pending_server`, `two_selects_without_waiting_end_in_the_last_one`, `a_persistent_failure_refuses_every_change_and_recovers_later`; `app_root_selection_test.dart` `a_selected_account_beats_an_older_live_one_and_stays_after_a_restart`, `missing_from_the_saved_servers_is_ignored_this_run_and_kept`, `an_unreadable_file_falls_back_and_stays_untouched`.
- [x] 35.6 "Open <other>" choices, told apart without showing an id (#691, #694); `app_root_selection_exits_test.dart` `offers_the_live_account_and_only_a_tap_opens_it`, `a_failed_save_still_opens_the_account_with_its_own_code`; `app_root_selection_choices_test.dart` `identical_accounts_get_distinct_labels_without_any_id`.
- [x] 35.7 The person's last choice wins over a start that finishes late, and no retry is prompted once they moved on (#699, #705); `app_root_selection_overlap_test.dart` `open_before_a_retry_finishes_drops_the_late_restore`, `a_failing_save_keeps_the_account_says_so_and_starts_nothing`; `app_root_stale_retry_test.dart` `a_retry_answered_after_open_shows_no_prompt_and_changes_nothing`.
- [x] 35.8 Follow a server, and stop following it (#700, #702); `app_root_selection_pending_exits_test.dart` `dont_follow_clears_it_and_it_stays_gone_after_a_relaunch`, `a_failed_clear_says_so_and_a_relaunch_offers_the_exits`, `saving_the_pending_server_itself_keeps_it`.
- [x] 35.9 A visible Back, a held Back while a server is added, and a draft that is let go with the person (#707, #716); `app_root_connect_back_test.dart` `the_address_page_has_a_visible_back_that_asks_nothing`, `what_was_typed_is_still_there_when_the_person_comes_back`; `app_root_connect_in_flight_test.dart` `after_a_save_the_field_and_the_kept_draft_agree`, `opening_an_account_lets_the_draft_go`.
- [x] 35.10 Sign in through the server's browser page and open the new account (#726); `sign_in_test.dart` `opens_the_browser_and_lands_on_the_signed_in_screen`, `a_sign_in_that_cannot_be_kept_leaves_the_selection_alone`, `a_new_server_signs_in_from_the_connected_step`.
- [x] 35.11 Say why a sign-in ended, and keep nothing when it did (#728); `sign_in_outcomes_test.dart` `every_reason_has_its_own_words`, `after_a_failure_the_next_attempt_can_finish`, `two_taps_in_the_same_frame_open_one_browser`.
- [ ] 35.12 Sign-in consent: the commit point at `adopt`, abandonment in phase A, the page held in phase B, no select, `setState` or navigation after the app closed, no session ever removed, the relaunch cases, codes only in logs; failing tests `sign_in_consent_test.dart` `closing_the_app_drops_the_sign_in_without_a_trace`, `every_other_action_waits_and_the_account_opens_when_it_is_kept`, `closing_the_app_while_it_is_kept_keeps_the_account_and_selects_nothing`.
- [ ] 35.13 One sign-in owned above the panels, state captured when it starts, and busy states that always clear; failing tests `sign_in_consent_test.dart` `leaving_by_the_address_screen_and_back_lets_a_new_sign_in_start_and_only_it_counts` and a stale-server and busy-reset test per competing save.
