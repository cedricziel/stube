# Tasks

Each group is one reviewable PR in dependency order. Start each task with its named failing test. Groups 1–3 deliver the first live provider. Group 4 adds the optional sidebar. Groups 5 and 6 can land independently after group 3.

## 1. Provider contract and discovery

Requires: core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)")

The manifest work builds on client-architecture tasks 10.1 and 10.2, the UI manifest endpoint. Task 10.3, a parity test, is not a prerequisite.

- [x] 1.1 Add the optional provider contribution, versioned response types and registry checks. Update the module and core-extension skills for the v1 contract and test `activity_provider_rejects_foreign_read_and_route`, `activity_provider_rejects_oversized_manifest`, `module_contract_round_trips_activity_contribution`, and `manifest_omits_disabled_and_unauthorized_providers`.

## 2. First provider from Files

Requires: shell-background-activity group 1; files group 26 ("External mounts: scanning"); mcp-host group 10

- [ ] 2.1 Register the Files read and parity tool using mount eligibility, `manage`, and lease-backed state. Run `make api-client` and update any affected Dart callers. Test `mount_scan_status_reports_live_leases_only`, `mount_scan_status_uses_current_generation`, `mount_scan_status_hides_ineligible_mounts_and_other_households`, `mount_scan_status_denies_member_and_link`, `mount_scan_status_matches_rest_and_mcp`, and `generated_client_decodes_mount_scan_status`.

## 3. Shell background work

Requires: shell-background-activity group 2; desktop-shell group 2 ("Clock service and the status bar"); client-architecture group 25 ("Background surfaces and mini-player host")

- [ ] 3.1 Add the shell store and scheduler with session and ACL invalidation, bounded refreshes, known-versus-unknown progress, and compatibility checks. Test `background_reads_without_loading_bundle`, `background_store_coalesces_and_caps_reads`, `old_epoch_cannot_restore_revoked_counts`, `expired_snapshot_hides_counts`, and `invalid_summary_does_not_read_legacy_fields`.
- [ ] 3.2 Render desktop icons, details, overflow, and compact entry. Update the Stube UI skill. Test `files_scan_survives_reload_and_window_close`, `new_provider_uses_existing_shell_renderer`, `background_work_is_independent_of_transfer_and_bell`, and browser test `keyboard_focus_survives_provider_removal_at_200_percent`.

## 4. Optional desktop sidebar

Requires: shell-background-activity group 3; desktop-shell group 9 ("Desktop context menu and background picker"); client-architecture group 11 ("Desktop state")

- [ ] 4.1 Persist `preferences.show_widgets` and compose the same detail renderer in the desktop sidebar. Collapse it for compact mode. Regenerate clients with `make api-client` if the desktop document schema changes and update affected callers. Update the UI component inventory if the details renderer is promoted. Test `widget_preference_defaults_off_on_legacy_state`, `widget_preference_replays_and_is_scoped`, and browser test `sidebar_reuses_store_and_collapses_in_compact`.

## 5. Photos adopts the provider contract

Requires: shell-background-activity group 3; photos groups 7, 16, 18

- [ ] 5.1 Add the authorized thumbnail summary to Photos status and its parity tool. Regenerate clients with `make api-client` and update affected callers, including mobile backup status if needed. Test `thumbnail_backlog_omits_private_assets`, `thumbnail_phase_uses_verified_derivation_state`, and `photos_background_summary_parity_without_shell_change`.

## 6. Music adopts the provider contract

Requires: shell-background-activity group 3; music groups 8, 10–12

- [ ] 6.1 Amend Music's owning library status requirement and filter index counts before aggregation. Add the common summary to the REST and MCP status service. Regenerate clients with `make api-client` and update affected callers. Test `music_pending_does_not_count_hidden_sources`, `music_retry_reason_requires_source_evidence`, and `music_background_summary_parity_without_shell_change`.

## 7. End-to-end verification

Requires: shell-background-activity groups 4–6

- [ ] 7.1 Extend the project `verify` skill and run its disposable check plus `make check`. Prove the final flow with `verify_activity_providers_report_same_state_after_reload_without_module_windows`, including a denied caller, the compact layout, and notification-independent access.
