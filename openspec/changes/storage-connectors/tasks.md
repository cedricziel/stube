# Tasks

## 1. Storage contract in stube-sdk

- [ ] 1.1 Add `stube_sdk::storage`: `SourcePath` (validated UTF-8 segments), `SourceId`, `Generation`, `StorageCapabilities`, `SourceEntry`, `SourceError` with `retryable`, and their tests; prove with failing tests `storage::tests::source_path_rejects_traversal`, `rejects_backslash_and_empty`, `round_trips_unicode`, `capabilities_serialize_stable`.
- [ ] 1.2 Add the read-only provider contract (`list`, `stat`, `read_range`, `etag`, `changed_since`) and a capability-gated `write` that returns `ReadOnly`; prove with failing tests `storage::tests::remote_write_is_read_only`, `range_returns_exact_length`, `stale_cursor_is_410`.
- [ ] 1.3 Add the worker client contract (`CONNECTORS_API_VERSION`, request/response types, timeouts, cancellation) and its wire fixtures; prove with failing tests `client::tests::version_mismatch_is_refused`, `request_times_out_as_unavailable`, `cancel_cancels_the_remote_read`.
- [ ] 1.4 Map the contract errors to RFC 9457 problems (`storage:read-only`, `invalid-path`, `unavailable`, `forbidden`, `not-found`, `stale-cursor`, `protocol-unsupported`, `tls`, `refused-redirect`) and document statuses; prove with failing tests `problem::tests::maps_every_source_error`, `never_includes_secret_material`.

## 2. Connector worker skeleton and supervision

- [ ] 2.1 Create `server/crates/stube-connectors` (`kind = "bin"`), one Unix socket, `v1` wire protocol, health endpoint over the socket only; prove with failing tests `tests/wire.rs::server_speaks_v1_only`, `health_is_socket_only`, `no_listening_tcp_port`.
- [ ] 2.2 Start and supervise the worker from `stube` behind the `storage-connectors` feature: spawn, restart on crash, expose status; prove with failing tests `supervisor::tests::restarts_after_crash`, `reports_failed_after_three_restarts`, `server_still_serves_when_worker_is_down`.
- [ ] 2.3 Enforce worker resource limits (no inherited env, rlimits, per-source concurrency) and a no-egress test for the server process; prove with failing tests `sandbox::tests::worker_env_has_no_parent_secrets`, `server_process_makes_no_outbound_connection`.

## 3. Local provider and legacy compatibility

- [ ] 3.1 Implement the `local` provider over canonical host paths with the existing protected-path rules; prove with failing tests `local::tests::path_outside_config_is_rejected`, `system_paths_are_protected`, `range_read_matches_file`.
- [ ] 3.2 Read `modules.files.external_mounts.<id>` into an implicit `local` source without rewriting the TOML, and keep the existing attach behaviour; prove with failing tests `legacy::tests::old_config_boots`, `same_mount_id_once`, `removing_key_removes_source_only_on_admin_action`.
- [ ] 3.3 Cover the local provider's identity and change semantics (inode+dev, rename detection); prove with failing tests `identity::tests::rename_keeps_source_id`, `replacement_bumps_generation`.

## 4. Sources schema, credentials and admin REST

- [ ] 4.1 Add migration `0006_storage_sources` with `core.storage_sources` (instance scope) and `core.storage_source_attachments` (RLS), plus startup invariants; prove with failing tests `migrations::tests::sources_are_instance_scoped`, `attachments_enforce_tenant_isolation`, `source_delete_cascades_attachments`.
- [ ] 4.2 Seal credentials with `Sealer` under `storage-source/<id>`, never return or log them, and refuse a target change that does not carry a new secret; prove with failing tests `secrets::tests::round_trip`, `listing_returns_has_secret_only`, `error_never_echoes_password`, `rotation_replaces_ciphertext`, `retarget_without_secret_is_rejected`, `secret_required_blocks_worker`.
- [ ] 4.3 Add admin REST routes: list/create/get/patch/delete source, test connection, rescan, status, attach and detach; with `extra_scopes: [instance:admin]` and `core:admin` in the MCP-visible listing; every mutating route, including test, requires a first-party admin token with `auth_time` within ten minutes and answers `401 urn:stube:problem:step-up-required` otherwise; prove with failing tests `tests/sources_api.rs::non_admin_is_forbidden`, `stale_admin_gets_step_up_required_on_every_mutation`, `test_requires_fresh_step_up`, `fresh_step_up_allows_the_call`, `unknown_kind_is_400`, `create_without_successful_test_is_422`, `retried_create_is_idempotent`, `status_lists_capabilities`.
- [ ] 4.4 Add the read-only MCP tool `core_storage_sources` with a `ParityCase`; prove with failing tests `tests/parity.rs::storage_sources_match_rest`, `member_sees_attached_only`, `no_mutating_mcp_tool_exists`.
- [ ] 4.5 Regenerate `server/openapi.json` and the Dart `stube_api` client; prove with `make api-client` leaving a clean tree and `make api-check` passing.

## 5. Attachments, Files integration and scanning

- [ ] 5.1 Attach a source into a Files folder (create folder, enqueue scan, 201, detach deletes indexed rows only); prove with failing tests `attach::tests::creates_folder_and_scan`, `second_attach_is_409`, `detach_keeps_remote_data`, `retried_attach_replays`.
- [ ] 5.2 Move Files' external mount scanner onto the connector contract while keeping `files.mount-scan`, availability states and events; prove with failing tests `scan::tests::new_file_indexed`, `removed_file_marked`, `unavailable_source_keeps_rows`, `scan_resumes_from_cursor`.
- [ ] 5.3 Emit `dev.stube.core.storage-source.*` events and purge attachments on `household.deleted`; prove with failing tests `events::tests::created_has_source_id`, `detached_purges_rows`, `household_delete_removes_attachments`.

## 6. Kernel mount supervisor for SMB and NFS

- [ ] 6.1 Mount CIFS and NFSv4.1 read-only into per-source directories with `ro,nodev,nosuid,noexec`, isolated mount namespaces where available; prove with failing tests `mount::tests::read_only_options_set`, `noexec_nodev_nosuid`, `one_mount_per_source`.
- [ ] 6.2 Reject SMB1, unsupported NFS versions and non-private metadata targets with the specified problems; prove with failing tests `mount::tests::smb1_refused`, `nfs_version_refused`, `metadata_address_refused`.
- [ ] 6.3 Ship the connector container in `deploy/compose` with only `CAP_SYS_ADMIN`/`CAP_DAC_READ_SEARCH`, no ports, and a cache volume; prove with `scripts/tests/test_check_deploy.py::connectors_container_is_restricted` and an image test that the server container still drops all capabilities.

## 7. SMB provider

- [ ] 7.1 List and stat a share through the mount, with normalized paths and depth limits; prove with failing tests against a Samba fixture: `smb::tests::lists_share_root`, `unicode_names`, `deep_tree_is_bounded`, `invalid_path_rejected`.
- [ ] 7.2 Serve ranges and validators; prove with failing tests `smb::tests::range_read_exact`, `if_none_match_304`, `no_etag_synthesizes_weak`.
- [ ] 7.3 Map authentication, offline and permission failures; prove with failing tests `smb::tests::bad_credentials_are_forbidden`, `host_down_is_unavailable_retryable`, `permission_denied_is_forbidden`.

## 8. NFS provider

- [ ] 8.1 Mount and list an NFSv4.1 export read-only; prove with failing tests against a fixture export: `nfs::tests::lists_export_root`, `path_escape_rejected`, `read_only_mount`.
- [ ] 8.2 Use NFS file handles for identity and renames; prove with failing tests `nfs::tests::rename_keeps_source_id`, `replacement_bumps_generation`, `hard_link_shared_identity`.
- [ ] 8.3 Serve ranges and map NFS errors; prove with failing tests `nfs::tests::range_read_exact`, `stale_handle_is_not_found`, `export_unmounted_is_unavailable`.

## 9. WebDAV provider and cache

- [ ] 9.1 PROPFIND listing and stat with depth limits, redirect refusal and Basic/Digest credentials over TLS; prove with failing tests against an nginx WebDAV fixture: `dav::tests::propfind_depth_one`, `redirect_refused`, `basic_over_tls_only`, `self_signed_needs_pin`.
- [ ] 9.2 Serve ranges, falling back to the worker cache when the server ignores `Range`; prove with failing tests `dav::tests::range_honoured`, `range_ignored_served_from_cache`, `if_none_match_304`, `weak_etag_marked`.
- [ ] 9.3 Map 401/403/404/5xx and timeouts to the taxonomy; prove with failing tests `dav::tests::unauthorized_is_forbidden`, `not_found_is_404`, `gateway_timeout_is_unavailable`.

## 10. Identity, change feed and resume

- [ ] 10.1 Implement `changed_since` with opaque cursors bound to source and generation, including rename reporting; prove with failing tests `changes::tests::cursor_is_opaque_and_scoped`, `stale_cursor_is_410`, `rename_reported_where_supported`, `fallback_reports_delete_create`.
- [ ] 10.2 Implement the scan fallback and resume after restart; prove with failing tests `scan::tests::resumes_after_crash`, `no_duplicate_rows`, `deletions_detected`, `generation_advances_once`.
- [ ] 10.3 Implement per-source metadata and range caches with bounded size and eviction; prove with failing tests `cache::tests::evicts_lru`, `range_cache_hits`, `never_caches_secrets`.

## 11. Photos and Music consumption

- [ ] 11.1 Add a source-backed `ContentSource` testkit and prove Photos reads originals and writes derivatives to managed blobs; prove with failing tests `photos::tests::reads_remote_original`, `derivative_stored_managed`, `source_offline_retries`.
- [ ] 11.2 Prove Music streams a remote track with range reads and caches a window; prove with failing tests `music::tests::plays_remote_track`, `seeks_with_range`, `source_offline_is_source_unavailable`.
- [ ] 11.3 Prove no protocol type reaches a module payload or API; prove with `scripts/tests/test_check_architecture.py::no_protocol_types_in_module_api` and a serialization test `payloads_have_source_relative_paths`.

## 12. Admin and Files UI

- [ ] 12.1 Add Admin → Storage → Sources: list, create (kind-specific form), test, rotate secret, attach to households, rescan, remove; prove with browser tests `source_create_smb_shows_test_result`, `secret_never_rendered`, `attach_requires_instance_admin`.
- [ ] 12.2 Update the Files Mounts panel to attach a source and show health, using the design-system components; prove with `mounts_panel_lists_sources`, `offline_source_shows_banner`, `read_only_notice_visible`.
- [ ] 12.3 Update `.claude/skills/stube-module` (storage contract for module authors), `.claude/skills/stube-ui`/`ui-components` (sources screens) and `docs/` with the connector model, credential scope and capability matrix; prove with `make spec-check` and the documented commands.

## 13. Integration and verification

- [ ] 13.1 Add fixture services to CI (Samba, NFS export, nginx WebDAV, MinIO for future) and a connector contract suite that runs every provider against the same cases; prove with a CI job `connectors` and `connectors_contract_suite_passes`.
- [ ] 13.2 Add an end-to-end test: create an SMB source, attach it, scan, read a file through Files, index it in Photos and stream it in Music; prove with `storage_connector_end_to_end`.
- [ ] 13.3 Run `make check` and the project `verify` skill against a throwaway deployment with only the local provider, and record the result in the PR.

## Workflow follow-up

- Archive the change after the project's review requirements are satisfied.
- Deploy the connector container to hive only after the storage subsystem is healthy.
