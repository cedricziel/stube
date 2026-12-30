# Tasks

Each numbered group is one PR of under ~500 changed lines. This change lands after the core changes it cites; groups 1 to 9 and 11 to 24 need only core-foundation, api-gateway, identity and mcp-host groups named in `Requires:` lines. Requires lines for other MVP changes cite the groups as they stand on those changes' branches (`make spec-check` skips changes that are not on `main` yet). Every task starts with the named test failing. Rust integration tests run against the `stube-db` Postgres harness; script tests are `unittest` modules under `scripts/tests/`; smoke scenarios are functions in `scripts/smoke/` and are exercised by `make smoke`.

## 1. `stube-ops` crate, CLI and healthcheck
Requires: core-foundation group 3 ("Configuration (`stube`)"); core-foundation group 11 ("Server startup and readiness (`stube`)")

- [ ] 1.1 Create `server/crates/stube-ops` with `[package.metadata.stube] kind = "core"` and wire it into the workspace; prove with the architecture check passing and `cargo build -p stube-ops`
- [ ] 1.2 Add the subcommand parser to the `stube` binary (`serve` default, `worker`, `healthcheck`, `upgrade`, `backup`, `restore`, `key`, `admin`); prove with `cli::tests::no_subcommand_means_serve`, `cli::tests::unknown_subcommand_exits_2_and_lists_subcommands` and `cli::tests::config_flag_still_works_without_subcommand`; set the server image's `CMD ["serve"]` and change `deploy/tests/image_test.sh::subcommand_default_is_serve` to expect it
- [ ] 1.3 Register `[ops]`, `[backup]` and `[upgrade]` with `ops.admin_password` secret; prove with `config::tests::defaults_match_design`, `config::tests::unknown_backup_key_names_backup_dot_key`, `config::tests::admin_password_file_is_read_and_redacted` and `tests/startup.rs::serve_refuses_ops_admin_password`
- [ ] 1.4 Implement `stube healthcheck`; prove with `tests/healthcheck.rs::ready_server_exits_0`, `tests/healthcheck.rs::migrating_server_exits_1` and `tests/healthcheck.rs::closed_port_exits_1_within_3s`, and add `deploy/tests/image_test.sh::healthcheck_exits_1_on_closed_port` (moved from 11.3)

## 2. Instance state and key commands
Requires: core-foundation group 7 ("`stube-db`: pool and migration runner"); core-foundation group 8 ("`stube-db`: tenancy and transactions"); core-foundation group 10 ("Sealing (`stube-sdk`, `stube-db`)")

- [ ] 2.1 Add migration `core/ops/0001_instance_state.sql` (D5) and the `state` store over `InstanceTx`; prove with `tests/state.rs::table_passes_the_startup_invariant_check`, `tests/state.rs::rows_are_invisible_outside_instance_scope` and `tests/state.rs::state_key_outside_allowed_set_is_rejected`
- [ ] 2.2 Derive key fingerprints from `core.sealing_keys.key_check`; prove with `key::tests::fingerprint_is_stable`, `key::tests::fingerprint_is_not_derived_from_key_bytes` and `key::tests::fingerprint_changes_with_version`
- [ ] 2.3 Implement `stube key fingerprint|verify|print`; prove with `tests/cli_key.rs::verify_accepts_a_copy_and_rejects_another_key`, `tests/cli_key.rs::print_fails_without_key_file_and_prints_nothing`, `tests/cli_key.rs::fingerprint_lists_each_version` and `tests/cli_key.rs::no_key_material_reaches_logs`

## 3. Provisioning and generated credentials
Requires: core-foundation group 9 ("`stube-db`: startup invariants")

- [ ] 3.1 Implement role, grant, `TEMP` and extension provisioning (D4); prove with `tests/provision.rs::fresh_database_passes_the_server_role_check`, `tests/provision.rs::second_run_changes_nothing`, `tests/provision.rs::postgres_15_is_refused_naming_16`, `tests/provision.rs::missing_pgvector_is_refused` and `tests/provision.rs::vector_update_runs_when_older_than_available`
- [ ] 3.2 Prove the backup role is read-only and bypasses row-level security with `tests/provision.rs::backup_role_cannot_create_or_delete` and `tests/provision.rs::backup_role_reads_all_households`, and that the application role is not a member of any superuser or `BYPASSRLS` role with `tests/provision.rs::app_role_has_no_elevated_membership`
- [ ] 3.3 Generate and rewrite credential files; prove with `tests/provision.rs::lost_files_reset_both_passwords`, `tests/provision.rs::credential_files_are_0400_and_owned_by_process_user`, `tests/provision.rs::existing_valid_files_are_kept` and `tests/provision.rs::passwords_never_reach_logs_at_debug`

- [ ] 3.4 Generate the ML worker token (`<keys>/ml/token`, 32 random bytes as hex, mode `0400`, never replaced when valid); prove with `tests/provision.rs::ml_token_is_generated_once`, `tests/provision.rs::short_token_is_replaced` and `tests/provision.rs::token_value_is_not_logged_or_in_env`

## 4. Backup sets: create and retention
- [ ] 4.1 Add the `pg` child-process runner (`PGPASSFILE` temp file, scrubbed output, timeouts); prove with `pg::tests::password_is_not_in_argv_or_env`, `pg::tests::passfile_is_0600_and_removed_on_exit` and `pg::tests::output_with_connection_url_is_scrubbed`
- [ ] 4.2 Implement `backup create` for the database (exported snapshot, `pg_dump --snapshot --exclude-extension`, manifest written last, modes `0700`/`0600`); prove with `tests/backup.rs::dump_contains_every_core_and_module_table`, `tests/backup.rs::concurrent_writes_yield_consistent_foreign_keys`, `tests/backup.rs::interrupted_backup_has_no_manifest`, `tests/backup.rs::manifest_has_no_key_material_or_credential`, `tests/backup.rs::set_modes_are_private` and `tests/backup.rs::application_url_is_refused_with_status_2`
- [ ] 4.3 Add `--with-blobs` (snapshot-bound blob list, copy-if-missing, manifests and README); prove with `tests/backup_blobs.rs::second_backup_copies_only_new_objects`, `tests/backup_blobs.rs::missing_object_fails_with_status_3`, `tests/backup_blobs.rs::upload_after_snapshot_is_not_included` and `tests/backup_blobs.rs::referenced_mode_records_valid_for_restore_until`
- [ ] 4.4 Add `--include-key`, `backup list` and `backup prune` (retention rules, incomplete cleanup); prove with `tests/backup.rs::default_set_contains_no_key_file`, `tests/backup.rs::include_key_copies_with_mode_0600_and_warns`, `tests/backup.rs::prune_keeps_newest_complete_and_never_touches_manual_or_pre_upgrade` and `tests/backup.rs::incomplete_directory_older_than_an_hour_is_removed`

## 5. Backup verification
- [ ] 5.1 Implement shallow `backup verify`; prove with `tests/verify.rs::flipped_byte_fails_checksum_with_status_3`, `tests/verify.rs::unreadable_dump_fails` and `tests/verify.rs::missing_blob_object_is_reported`
- [ ] 5.2 Implement `--deep` (scratch database, restore, invariant check, row counts, drop in all cases); prove with `tests/verify.rs::deep_verify_passes_and_leaves_no_scratch_database`, `tests/verify.rs::failed_deep_restore_still_drops_scratch_database` and `tests/verify.rs::deep_verify_never_touches_the_instance_database`

## 6. Restore
- [ ] 6.1 Implement restore preconditions (sessions, non-empty target, `--replace-existing --confirm`, key fingerprint, `--key-file`); prove with `tests/restore.rs::open_session_is_refused_with_status_2`, `tests/restore.rs::non_empty_target_is_refused`, `tests/restore.rs::replace_with_wrong_confirmation_changes_nothing`, `tests/restore.rs::wrong_key_is_refused_before_any_change`, `tests/restore.rs::missing_key_without_key_file_is_refused` and `tests/restore.rs::key_file_is_installed_with_mode_0600`
- [ ] 6.2 Implement the restore itself (`provision`, `pg_restore --role=stube --single-transaction`, invariant check); prove with `tests/restore.rs::restored_tables_are_owned_by_stube_with_forced_rls`, `tests/restore.rs::server_role_and_policy_checks_pass_after_restore`, `tests/restore.rs::failure_midway_rolls_back_completely` and `tests/restore.rs::sealed_values_open_after_restore`
- [ ] 6.3 Copy blobs back and verify presence; prove with `tests/restore_blobs.rs::restored_blobs_download_with_original_bytes`, `tests/restore_blobs.rs::set_without_blobs_after_grace_reports_missing_and_exits_3` and `tests/restore_blobs.rs::no_blobs_flag_skips_copy`

## 7. Scheduled backups
- [ ] 7.1 Implement `backup schedule` (tick, last-run from manifests, retention, backoff) and `backup healthcheck`; prove with `tests/scheduler.rs::restart_does_not_repeat_a_recent_backup`, `tests/scheduler.rs::failed_run_retries_with_capped_backoff`, `tests/scheduler.rs::retention_prunes_only_scheduled_sets`, `tests/scheduler.rs::stale_heartbeat_fails_healthcheck` and `tests/scheduler.rs::schedule_off_runs_no_backup`

## 8. Upgrade command and plan
Requires: core-foundation group 7 ("`stube-db`: pool and migration runner"); core-foundation group 9 ("`stube-db`: startup invariants"); distribution group 4 ("Backup sets: create and retention"); distribution group 5 ("Backup verification"); distribution group 3 ("Provisioning and generated credentials")

- [ ] 8.1 Add `plan()` to `stube-db` and the set digests; prove with `tests/plan.rs::plan_lists_pending_without_applying`, `plan::tests::digest_ignores_input_order`, `plan::tests::prefix_check_per_source` and `tests/plan.rs::database_newer_than_binary_is_reported`
- [ ] 8.2 Implement the preflight and `MIN_UPGRADE_FROM` (deployed record, unrecorded prefix rule); prove with `tests/upgrade.rs::skipped_release_is_refused_naming_the_one_to_install`, `tests/upgrade.rs::supported_step_proceeds`, `tests/upgrade.rs::unrecorded_database_needs_prefix_applied_set`, `tests/upgrade.rs::tools_older_than_database_are_refused` and `tests/upgrade.rs::database_newer_than_binary_exits_2_before_backup`
- [ ] 8.3 Implement the copy step of `stube upgrade` (plan from the backup login, database-only `pre-upgrade` set, lock wait, retention by state of the applied migrations (newest set of each of the newest two states), no destination, full or missing destination, `STUBE_UPGRADE__WITHOUT_COPY`); prove with `upgrade::tests::a_fresh_database_needs_no_copy`, `upgrade::tests::a_pending_migration_needs_a_copy`, `upgrade::tests::a_database_newer_than_the_binary_is_refused`, `upgrade::tests::no_destination_is_a_line_not_a_stop`, `upgrade::tests::a_destination_that_cannot_take_the_copy_stops_unless_switched`, `upgrade::tests::an_update_that_stops_half_way_keeps_the_copy_made_before_it` and `upgrade::tests::only_the_newest_two_states_are_kept_and_other_kinds_are_left_alone` and `deploy/tests/pre_upgrade.sh`
- [ ] 8.5 `stube restore --keep-files` for a database-only set, listing files missing from the store with exit 3; prove with `restore::tests::a_database_only_set_needs_keep_files`, `restore::tests::missing_files_are_listed` and `deploy/tests/pre_upgrade.sh`
- [ ] 8.4 Add `--plan` output; prove with `tests/upgrade.rs::plan_flag_prints_and_changes_nothing`

## 9. What the server says about an update
Requires: distribution group 8 ("Upgrade command and plan")

- [x] 9.1 The Compose `upgrade` service runs `stube upgrade` with the destination mounted; prove with `scripts/tests/test_check_deploy.py::test_upgrade_service_runs_the_copy_step`, `::test_backup_overlay_gives_the_copy_step_the_destination` and `::test_the_switch_reaches_the_copy_step`
- [x] 9.2 `stube upgrade` leaves what became of the update in `update.json` next to the master key file, and `GET /api/v1/system/backup` and MCP `core_backup_status` return it as `last_update`; prove with `upgrade::tests::what_became_of_an_update_is_left_for_the_server` and `tests/system_backup.rs::an_update_without_a_copy_is_reported`
- [ ] 9.3 The admin overview (`web/system`) says whether the last update had a copy; prove with `web/system/test/admin/overview.test.ts::says_whether_the_last_update_had_a_copy`
- [ ] 9.4 The server records `no_step` when it migrated a non-empty database and the step did not run for this update; prove with `update_record::tests::a_fresh_database_writes_nothing`, `::nothing_applied_leaves_the_record`, `::an_old_record_is_replaced`, `::a_fresh_record_is_kept`, `::a_restart_after_the_update_leaves_the_record` and `::the_next_update_is_noted_again`, `::a_start_that_dies_half_way_keeps_the_copy_record`, `::a_later_update_without_the_step_is_noted_after_a_half_way_start`, `::a_start_without_the_step_that_dies_half_way_stays_no_step` and `::a_mark_left_when_nothing_is_pending_is_cleared`, `tests/system_backup.rs::an_update_without_the_step_is_reported` and `web/system/test/admin/overview.test.ts::says_when_the_update_ran_without_the_step`

## 10. Admin system endpoints
Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)"); api-gateway group 6 ("stube-gateway: authentication and scopes (scope `server`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); identity group 8 ("First-run bootstrap"); identity group 24 ("`/api/v1/admin` instance administration"); mcp-host group 6 ("Core tools and parity harness")

- [ ] 10.1 `GET /api/v1/admin/system`; prove with `tests/api_system.rs::instance_admin_reads_status`, `tests/api_system.rs::household_admin_token_is_403`, `tests/api_system.rs::member_is_403`, `tests/api_system.rs::no_token_is_401`, `tests/api_system.rs::link_principal_is_403`, `tests/api_system.rs::unreadable_backup_directory_is_reported_not_an_error`, `tests/api_system.rs::rollback_window_is_backup_time_plus_gc_grace` and `tests/api_system.rs::body_contains_no_secret`
- [ ] 10.2 `POST /api/v1/admin/system/key-backup-acknowledgement`; prove with `tests/api_system.rs::acknowledge_records_state`, `tests/api_system.rs::retry_with_same_idempotency_key_returns_stored_state`, `tests/api_system.rs::stale_fingerprint_is_409_conflict`, `tests/api_system.rs::malformed_fingerprint_is_400_with_pointer`, `tests/api_system.rs::stale_auth_time_is_step_up_required`, `tests/api_system.rs::household_admin_post_is_403_and_records_nothing`
- [ ] 10.3 Startup warning and rotation reset; prove with `startup::tests::warns_at_every_start_until_acknowledged` and `tests/api_system.rs::added_key_version_resets_acknowledgement`
- [ ] 10.4 Add `links.source` to discovery from the build-time `STUBE_SOURCE_URL`; prove with `tests/discovery.rs::source_link_matches_build_value`
- [ ] 10.5 Prove the endpoints are not MCP tools with `tests/mcp_surface.rs::no_tool_reads_system_status_or_acknowledges_key_backup`
- [ ] 10.6 Implement the optional `[identity] setup_token` in identity's bootstrap (Amends); prove with `tests/bootstrap.rs::preset_token_opens_setup_and_log_hides_it`, `tests/bootstrap.rs::short_preset_token_fails_startup_naming_the_key` and `tests/bootstrap.rs::preset_token_is_ignored_after_setup`

## 11. Server image
Requires: client-architecture group 1 ("Web workspace and toolchain")

- [x] 11.1 Add `deploy/image/versions.toml` and `deploy/image/runtime-packages.txt` and the checker `scripts/check-deploy.py` image rules (digest-pinned `FROM`, declared packages, client tool major equals database major); prove with `scripts/tests/test_check_deploy.py::test_unpinned_from_is_reported`, `::test_undeclared_package_fails_naming_it` and `::test_client_major_must_equal_database_major`
- [x] 11.2 Write the three-stage `server/Dockerfile` (web stage running `make web` with `STUBE_WEB_REQUIRED=1`, `cargo auditable --locked`, Debian runtime, user 10001, ENV defaults, licenses, labels); prove with the image test `deploy/tests/image_test.sh::web_stage_failure_fails_the_build`, `::contents_have_no_node_cargo_git_or_source`, `::labels_match_release_inputs` and `::pg_dump_major_matches_pinned_database`
- [x] 11.3 Prove runtime behaviour in the image with `deploy/tests/image_test.sh::starts_read_only_with_cap_drop_all`, `::runs_as_arbitrary_non_root_user_on_owned_volumes` and `::subcommand_default_is_serve` (`::healthcheck_exits_1_on_closed_port` moved to 1.4, which adds the command)
- [x] 11.4 Generate `THIRD-PARTY.txt` from Cargo and npm trees at build time; prove with `deploy/tests/image_test.sh::third_party_licenses_list_every_direct_dependency`

## 12. ML wiring, model fetch and geo data
Requires: photo-intelligence group 2 ("Worker skeleton: configuration, token, health and metrics (`stube-ml`)"); photo-intelligence group 3 ("Model fetch and verification (`stube-ml`)"); photos group 9 ("Offline geocoding and map"); distribution group 3 ("Provisioning and generated credentials")
Requires: photo-intelligence group 24 ("Container image")

- [ ] 12.1 Add the build of photo-intelligence's `stube-ml` image to CI and the contract tests; prove with `deploy/tests/ml_image_test.sh::runs_non_root_with_read_only_root`, `::has_no_model_files`, `::serve_reaches_ready_without_egress`, `::routes_need_the_bearer_token` and `::unhashed_python_requirement_fails_build`
- [ ] 12.2 Prove model fetching against a local HTTP fixture with `deploy/tests/ml_image_test.sh::checksum_mismatch_deletes_partial_and_exits_non_zero`, `::second_run_makes_no_request`, `::previously_verified_models_survive_a_failed_fetch` and `::profile_argument_selects_models`
- [ ] 12.3 Add `deploy/image/ml-profiles.toml` and its check (D16); prove with `scripts/tests/test_check_deploy.py::test_profile_ids_exist_in_the_catalog_snapshot`, `::test_off_profile_maps_models_to_none` and `::test_default_and_quality_name_distinct_keys`
- [ ] 12.4 Implement `stube data fetch` over `deploy/image/datasets.lock` (hash check, `.partial`, marker `/data/photos/geo-data.json`, idempotent) writing exactly `/data/photos/geonames/{cities1000.txt,admin1CodesASCII.txt,countryInfo.txt}` and `/data/photos/basemap/{ne_50m_land.geojson,ne_50m_admin_0_boundary_lines_land.geojson,ne_50m_populated_places_simple.geojson}`; prove with `tests/data_fetch.rs::hash_mismatch_deletes_partial_and_exits_non_zero`, `tests/data_fetch.rs::matching_marker_makes_no_request`, `tests/data_fetch.rs::writes_only_below_data_photos`, `tests/data_fetch.rs::layout_matches_the_documented_folders_and_file_names` and `tests/data_fetch.rs::interrupted_download_resumes_cleanly`

## 13. Compose stack
- [x] 13.1 Write `compose.yaml`, `.env.example` and `init.sh`; prove with `scripts/tests/test_check_deploy.py::test_compose_config_lists_seven_services`, `::test_init_creates_env_and_secret_once` and `::test_missing_public_url_fails_before_start`
- [x] 13.2 Add start order, health checks, networks and hardening; prove with `scripts/tests/test_check_deploy.py::test_depends_on_conditions`, `::test_every_stube_service_is_hardened`, `::test_only_stube_publishes_a_port`, `::test_db_ml_and_fetchers_are_networked_correctly` and `::test_forbidden_options_are_rejected`
- [x] 13.3 Add volumes, secrets and the loopback default; prove with `scripts/tests/test_check_deploy.py::test_named_volumes_and_modes`, `::test_no_password_in_config_output` and `::test_published_port_binds_loopback_by_default`
- [ ] 13.4 (Services `ml`, `ml-models` and `geo-data` are declared under the Compose profiles `ml` and `geo-data`, off by default, since group 13; this task wires `STUBE_ML_PROFILE` to them, the token and the geo-data one-shot once photo-intelligence group 24 and task 12.4 land; `geo-data` needs `photos/` to exist in `data` before its subpath mount works.) Add the ML switch and the geo-data one-shot (D16); prove with `scripts/tests/test_check_deploy.py::test_off_profile_starts_no_ml_service`, `::test_ml_mounts_only_the_ml_token_subpath`, `::test_stube_and_ml_read_the_same_token_file`, `::test_geo_data_mounts_only_data_photos_and_has_no_credential` and `::test_stube_does_not_depend_on_ml_or_geo_data`

## 14. TLS overlay and external mounts
- [ ] 14.1 Add `compose.tls.yaml` (Caddy pinned by digest, trusted proxies, no direct publish) and `init.sh --check`; prove with `scripts/tests/test_check_deploy.py::test_overlay_unpublishes_stube_port`, `::test_overlay_sets_trusted_proxies` and `::test_domain_must_match_public_url`
- [ ] 14.2 Add `external-mounts.example.yaml` with ids `^[a-z0-9][a-z0-9-]{0,23}$`, the optional `households` list and the `--` id check in `init.sh --check`; prove with `scripts/tests/test_check_deploy.py::test_mount_households_render_as_json_array`, `::test_mount_id_with_double_hyphen_is_rejected` and `scripts/tests/test_check_deploy.py::test_external_mount_is_read_only_without_host_path_creation` and, in group 19, the smoke scenario `external_mount_write_fails_read_only`
      Requires: files group 24 ("External mounts: safe opener"); files group 25 ("External mounts: attach and administration")

## 15. TrueNAS app: definition and questions
- [ ] 15.1 Create the app directory with `app.yaml`, `ix_values.yaml` (digest-pinned images), `README.md` and `catalog-ref.txt`; prove with `scripts/tests/test_check_deploy.py::test_required_catalog_files_exist`, `::test_app_version_equals_workspace_version` and `::test_ix_values_images_are_pinned`
- [ ] 15.2 Write `questions.yaml` (seven groups, private secrets, `db_admin_password` minimum length, mount id pattern and optional households, `photo_intelligence.mode`, `geo_data.enabled`, web push, `extra_ca_file`, `config_file`); prove with `scripts/tests/test_check_deploy.py::test_question_groups_are_the_seven_defined`, `::test_secret_questions_are_private`, `::test_only_two_password_questions`, `::test_photo_intelligence_has_three_values_default_default` and `::test_web_push_contact_is_required_when_enabled` and `::test_every_question_has_test_values`
- [ ] 15.3 Check whether the pinned library or install UI can generate the admin password, and whether its storage helpers can mount a subpath (D1: `ml/` of `keys`, `photos/` of `data`), and record both results in design D10; prove with the documented outcome in `deploy/truenas/ix-dev/community/stube/README.md` and `::test_db_admin_password_is_required_or_generated`

## 16. TrueNAS app: template, render and parity
Requires: distribution group 13 ("Compose stack")

- [ ] 16.1 Write `templates/docker-compose.yaml` and test values (`basic`, `external-mounts`, `smtp`, `host-paths`); prove with the CI render step `catalog_render_basic_passes_docker_compose_config`, `catalog_render_external_mounts_is_read_only`, `catalog_render_smtp_uses_secret_file`, `catalog_render_host_paths_applies_perms_only_to_app_storage`, `catalog_render_ml_off_has_no_ml_services`, `catalog_render_ml_quality_fetches_quality_models`, `catalog_render_mount_households_are_json` and `catalog_render_config_file_is_read_only`
- [ ] 16.2 Add template validation (https public URL, bare IP, setup token length and charset, mount overlap, duplicate ids, SMTP required fields); prove with render-failure tests `render_http_public_url_fails_naming_public_url`, `render_bare_ip_fails`, `render_short_setup_token_fails`, `render_overlapping_external_paths_fail_naming_both`, `render_external_path_containing_data_fails` and `render_smtp_without_from_fails`, `render_mount_id_with_double_hyphen_fails` and `render_web_push_without_contact_fails`
- [ ] 16.3 Write `scripts/check-deploy-parity.py` and `parity-exceptions.yaml`; prove with `scripts/tests/test_check_parity.py::test_identical_documents_pass`, `::test_missing_cap_drop_is_reported_with_service_and_setting` and `::test_truenas_only_services_need_an_exception`
- [ ] 16.4 Add the CI job that checks out `truenas/apps` at `catalog-ref.txt` and runs the render, metadata and port checks; prove by the job failing on a deliberately duplicated default port in a fixture, `ci_port_collision_fixture_fails`

## 17. Deploy checks
- [ ] 17.1 Add version coherence (workspace, compose default, `app_version`, ML tag) and `make deploy-check`; prove with `scripts/tests/test_check_deploy.py::test_version_drift_names_both_files_and_values` and `::test_stube_and_ml_must_share_a_release`
- [ ] 17.2 Add workflow pinning and permission checks; prove with `scripts/tests/test_check_deploy.py::test_unpinned_action_is_reported_with_line`, `::test_id_token_write_only_in_signing_jobs`
- [ ] 17.3 Add `deploy/security/accepted.yaml` validation (reason, expiry); prove with `scripts/tests/test_check_deploy.py::test_entry_without_reason_fails` and `::test_expired_entry_is_treated_as_absent`
- [ ] 17.4 Extend `release-please-config.json` `extra-files` and the "sync" step (`scripts/bump-catalog-version.py`); prove with `scripts/tests/test_bump_catalog_version.py::test_bump_increments_patch_once` and a dry run of release-please config validation in CI

## 18. Smoke test: harness and first run
Requires: identity group 8 ("First-run bootstrap"); identity group 12 ("Authorization endpoint, prompt and consent"); distribution group 10 ("Admin system endpoints"); distribution group 13 ("Compose stack")

- [ ] 18.1 Write the harness (`stack.sh`: unique project, temp dir, free port, labels, trap cleanup, remote-endpoint refusal, tiers); prove with `scripts/tests/test_smoke_harness.py::test_cleanup_runs_on_failure_and_removes_only_labelled_resources`, `::test_interrupt_exits_130_after_cleanup`, `::test_remote_docker_host_is_refused` and `::test_existing_project_is_untouched`
- [ ] 18.2 Implement the first-run scenario (health, readiness, discovery, shell, setup single-use, OIDC password sign-in, key print and verify, acknowledgement, no secret in container environments); prove with scenarios `first_run_setup_token_is_single_use`, `first_run_status_requires_acknowledgement` and `first_run_no_password_in_container_env`
- [ ] 18.3 Add the misconfiguration scenarios (key deleted, plain HTTP, admin password on server); prove with `misconfiguration_key_deleted_names_master_key_file`, `misconfiguration_plain_http_public_url_refused` and `misconfiguration_admin_password_on_server_refused`

## 19. Smoke test: data, backup, restore, upgrade
Requires: files group 8 ("Create and replace files from uploads"); files group 9 ("Downloads and archives"); photo-intelligence group 4 ("Image and text embedding inference (`stube-ml`)"); photo-intelligence group 10 ("Asset state, reconcile and the processing job (`photos`)"); photo-intelligence group 12 ("Search documents, person search source and refresh (`photos`)"); distribution group 6 ("Restore"); distribution group 8 ("Upgrade command and plan"); distribution group 9 ("What the server says about an update"); distribution group 18 ("Smoke test: harness and first run")

- [ ] 19.1 Data and isolation scenarios (upload, second household, restart, force-recreate); prove with `data_survives_restart_and_recreate`, `data_other_household_gets_404` and `external_mount_write_fails_read_only`
- [ ] 19.2 Full-tier ML scenarios (semantic hit, ML unavailable, no egress); prove with `ml_semantic_hit_for_fixture_photo`, `ml_stopped_upload_still_succeeds`, `ml_container_has_no_egress`, `ml_wrong_token_is_401` and `geo_data_fetch_from_fixture_enables_geocoding`
- [ ] 19.3 Backup and restore scenarios (round trip, no key, corrupted set); prove with `backup_restore_round_trip`, `restore_without_key_exits_2_and_leaves_database_empty` and `backup_corrupt_set_is_refused`
- [ ] 19.4 Upgrade scenarios (N-1 to N, guard, rollback, oldest supported on nightly); prove with `upgrade_previous_release_to_current`, `upgrade_without_a_destination_goes_on`, `upgrade_rollback_restores_previous_release` and `upgrade_oldest_supported_release`
- [ ] 19.5 Add `deploy/upgrade-from.txt` and the PostgreSQL major-bump rehearsal (dump on 17, restore on the next major) as a nightly scenario; prove with `postgres_major_bump_via_restore`

## 20. Image workflows: build, merge, scan
- [x] 20.1 Add reusable `images.yml` (native per-architecture builds pushed by digest, `provenance: false`, `sbom: false`, merge to an untagged index) and call it from `ci.yml` for pull requests (amd64, no push, `packages: read`); prove with the workflow lint test `scripts/tests/test_check_deploy.py::test_pr_image_job_has_read_only_packages_permission` and a PR run showing no registry write; `edge.yml` also calls it once CI passes on a push to `main` (amd64 and arm64 on native runners, each tested before its push) and tags the merged index `edge` and `sha-<commit>`: unscanned and unsigned builds for hosts that track `main`, never a release tag
- [ ] 20.2 Add the `smoke` job (quick tier, path filter) to `ci.yml` and to the `needs` of the required `ci` job, plus the nightly full-tier workflow; prove with `::test_ci_needs_includes_smoke` and a failing-smoke fixture that turns the `ci` check red
- [ ] 20.3 Add the Trivy scan step with `accepted.yaml` handling; prove with `scripts/tests/test_check_deploy.py::test_scan_step_uses_high_critical_ignore_unfixed_exit_code_1` and a fixture image with a known fixable HIGH that fails the job

## 21. Release: sign, attest, tag, assets
Requires: distribution group 20 ("Image workflows: build, merge, scan")

- [ ] 21.1 Add the publish jobs to `release-please.yml` gated on `release_created` and a `workflow_dispatch` input `tag`; prove with `scripts/tests/test_check_deploy.py::test_publish_jobs_are_gated_on_release_created` and `::test_dispatch_accepts_a_tag`
- [ ] 21.2 Add the full-tier smoke gate against merged digests and the ordering (push by digest, merge, smoke, scan, sign and attest, tag); prove with `::test_tag_job_needs_sign_and_scan_and_smoke` and a dry run on a throwaway tag in a fork repository showing no tag after a forced signing failure
- [ ] 21.3 Add keyless cosign signing by digest, GitHub attestations (provenance and SPDX SBOM) and the self-verify step; prove with the dry run's `cosign verify` and `gh attestation verify` steps passing and `::test_signing_jobs_have_id_token_and_attestations_write`
- [ ] 21.4 Add tagging (version, minor, major from 1.0, `latest` for stable only) and idempotent re-run; prove with `scripts/tests/test_release_tags.py::test_prerelease_gets_only_exact_tag`, `::test_stable_gets_version_minor_major_latest` and `::test_zero_major_gets_no_major_tag`, and a dry-run re-run that changes nothing
- [ ] 21.5 Add release assets and the "Images" notes section (`render-release-values.py`, compose bundle, TrueNAS bundle); prove with `scripts/tests/test_render_release_values.py::test_digests_are_filled_into_compose_and_ix_values` and `::test_bundle_app_version_equals_release_version`

## 22. Docs and skills
- [ ] 22.1 Write `docs/operations/{first-run,compose,truenas,backup,upgrade,verify-images}.md` and the README section; prove with `scripts/tests/test_check_deploy.py::test_first_run_doc_steps_match_the_smoke_scenario_order`, `::test_truenas_doc_names_install_via_yaml_as_supported_path` and `::test_verify_images_doc_command_matches_publish_job`
- [ ] 22.2 Update `.claude/skills/verify/SKILL.md` with the stack mode (`make smoke`, quick tier, isolation, "never touches an existing project") and `.claude/skills/stube-module/SKILL.md` with the `runtime-packages.txt` rule and the `/data/scratch` location; prove with `scripts/tests/test_check_deploy.py::test_verify_skill_mentions_stack_mode_and_cleanup` and by running the skill's stack mode end to end
- [ ] 22.3 Update `CLAUDE.md` commands (`make deploy-check`, `make smoke`) and layout (`deploy/`, `server/crates/stube-ops`); prove with `scripts/tests/test_check_deploy.py::test_claude_md_lists_deploy_commands`

## 23. OpenAPI and Dart client

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"); api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [ ] 23.1 Regenerate the OpenAPI document and the Dart API client for the two system endpoints; prove with the api-gateway snapshot test `openapi_document_matches_snapshot` (updated) and `dart analyze` passing; no Flutter app exists yet to update, and the Admin app's use of the endpoints is client-architecture's

## 24. Verification

- [ ] 24.1 Run `make check` (including `make deploy-check`), `make smoke` with both tiers and the project `verify` skill in stack mode; all pass

## 25. Compose backup credential isolation (D4, group 3 prerequisite for #1593)

- [x] 25.1 Prove with `deploy/tests/backup_role.sh` (two forced-RLS rows, denied write, denied app access, repeat provisioning) and `test_backup_credential_is_isolated` that the interim Compose provisioner supplies only the read-only backup credential to the scheduler.

## 26. Portable Compose snapshot (D7, first slice of group 4)

- [x] 26.1 Exercise `deploy/tests/recovery.sh` against local PostgreSQL. Reject the application URL, capture all household rows and original bytes, reject a missing object, keep the key separate and publish only complete sets. Exercise child credential isolation with `pg::tests::passfile_is_private_and_ephemeral`.

## 27. Verify portable recovery sets (group 5)

- [x] 27.1 Extend `deploy/tests/recovery.sh` to catch a changed dump and a missing object offline and to verify forced RLS, row counts and scratch database and disposable login cleanup on success and mismatch. Assert the provisioning session holds the drill lock, the restore client uses only the disposable login and cleanup survives an idle provisioning connection timeout. Check missing tools and bad provisioning settings in the drill and preserve the original failure in `cleanup_failure_preserves_verification_error`.

## 28. Clean replacement only (group 6)

- [x] 28.1 Extend `deploy/tests/recovery.sh` to discard the source cluster, refuse missing and foreign keys, corrupted sets and non-empty destinations, then boot on a new cluster with restored originals and an independently saved key. Preserve the separate destructive replacement task in group 6.

## 29. Scheduled portable copies on separate storage (group 7)

- [x] 29.1 Extend `deploy/tests/recovery.sh` to run a due tick, retry after destination loss, skip a recent set and restore the scheduled copy. Prove capped retry, retention and stale health in `schedule::tests`.
- [x] 29.2 Prove with `test_backup_overlay` that the operator can select a pre-existing off-host mount with host path creation disabled and no server write access.

## 30. Household proof on a new cluster (group 19.3)

- [x] 30.1 Run `deploy/tests/recovery.sh` with `household.py` against disposable local clusters. Sign up, invite another member, upload originals, share one file, make an album, restore the scheduled set after source removal and repeat authorized and denied reads.

## 31. Operator recovery guide (group 22)

- [x] 31.1 Prove the recovery overlay mounts only the selected destination read-only at /recovery and writes to the replacement data volume with `test_recovery_overlay`. Document key custody, exclusions, retry and the clean restore drill.

## 32. Image recovery drill (group 19.3)

- [x] 32.1 Run `deploy/tests/compose_recovery.sh` in the image job against stube:ci. Use a unique project, a separate tmpfs destination and fresh volumes after teardown. Verify the scheduled copy, missing marker refusal, invitation, restored bytes and authorization.

## 33. Version numbers after a restore

- [x] 33.1 Add `core.next_version(n)` and the floor a restore records and a start applies. Prove with `stube-db/tests/versions.rs`, `a_start_raises_the_version_floor_a_restore_recorded` and the restore finish test.
- [x] 33.2 Raise the Files node versions and photo album revisions with `core.next_version`, new nodes and timeline bucket tags included. Prove with `a_tag_from_before_a_restore_matches_nothing_written_after_it`, `a_revision_from_before_a_restore_is_412_after_new_edits`, `bucket_etags_from_before_a_restore_match_nothing_after_it` and `deploy/tests/recovery.sh`.
- [x] 33.3 Raise the remaining client-sent counters with it: shopping list, account, household settings, web desktop. Prove with `a_revision_from_before_a_restore_conflicts` and the three `..._from_before_a_restore_is_412_after_it` tests.

## 34. Refuse a set from a newer server

- [x] 34.1 Refuse, before changing anything, a set whose dump records a migration this server does not have. Prove with `newer::tests::only_a_migration_this_server_lacks_is_newer` and `deploy/tests/recovery.sh`.

## 35. Failed runs and damaged sets

- [x] 35.1 Remove the set a failed `backup create` run made, and only that one; name the file or table in integrity errors. Prove with `deploy/tests/recovery.sh`.

## 36. A full backup destination is named

- [x] 36.1 Say that the destination is full, remove nothing and leave `.stube-backup-full` behind; prove with `stube-ops` `a_full_destination_is_named_only_when_certain` and `the_full_mark_follows_the_last_attempt`

## 37. An admin sees how old the last good backup is

- [x] 37.1 Record each backup attempt in the database, return it from `GET /api/v1/system/backup` and show it in web Admin; prove with `stube` `system_backup` (all five), `stube-db` `backups` (all four), `migrate::tests::the_backup_recorder_is_trusted_by_source_version_and_exact_text`, `migrate::tests::a_module_may_still_not_elevate_a_function`, `stube-ops` `finishing_leaves_every_household_at_an_epoch_the_old_server_cannot_reach`, `web/system/test/admin/overview.test.ts` and `deploy/tests/recovery.sh`.

## 38. An instance admin is told when backups stop

- [x] 38.1 Decide the alert on the server and show it in the web shell, closable for a day; let an instance admin without household management open the backups. Prove with `stube` `system::tests`, `web/shell/test/backup-notice.test.ts`, `web/shell/test/browser/backup-notice.test.ts` and `web/system/test/admin/admin.test.ts`.

## 39. Read backup health in first-party sessions

- [x] 39.1 Share the report between REST and MCP with live admin checks. Prove with `only_hubs_callbacks_and_their_handoff_are_accepted`, `backup_health_matches_across_first_party_sessions`, `household_owners_and_members_are_refused` and `an_instance_admins_other_credentials_are_refused`. Run focused checks, verify and required CI.

## 40. Recheck a backup and plan recovery in web Admin

- [x] 40.1 Show a stopped schedule and host recovery guidance. Prove with `rechecking_clears_a_revoked_notice`, `stopped_backups_can_be_rechecked` and `only_instance_admins_hear_about_backups`. Run web checks, verify and required CI.

## 41. Read backup health in Hub Settings

- [x] 41.1 Show the same report, including whether the last update had a copy, and guarded recovery guidance in Hub. Prove with `backup_health_in_settings`, `backup_health_is_private`, `backup_update_copy_status_in_english`, `backup_update_copy_status_in_german` and `backup_update_copy_status_in_germanFormal`. Run Flutter checks, verify and required CI.

## 42. Record only backups that passed inspection

- [x] 42.1 Verify manual and scheduled sets before publishing a manifest. Prove with an unreadable manual dump and a database outage in `deploy/tests/recovery.sh`. Cover every stale outcome in `eight_days_without_a_good_backup_means_they_stopped`. Run verify and required CI.
