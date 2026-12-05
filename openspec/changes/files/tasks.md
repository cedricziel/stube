# Tasks

Each numbered group is one PR of under ~500 changed lines. Test names are the failing tests written first. Integration tests run against the `stube-db` Postgres harness, a temporary-directory blob backend and temporary directories for external mounts. Parity tests use mcp-host's `ParityCase` harness. Groups 1–2 extend the SDK and the core (scopes `sdk`, `core`); all other groups are module work (scope `files`) except group 30 (`ui`) and group 31 (`sdk`, `ci`). Web UI groups also need the client-architecture change; those needs are stated on `Also requires:` lines, because that change's group numbers are not known yet.

## 1. SDK: object content contract

Requires: core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)"), core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)"), blob-storage group 1 ("Contract types in stube-sdk").

- [ ] 1.1 Add `stube_sdk::content` (`ContentMeta`, `ContentRead`, `ContentSource` contribution keyed by object type, `Content` trait), all `#[non_exhaustive]` with constructors; prove with `content::tests::source_key_is_object_type` and `content_source_for_foreign_prefix_is_rejected`
- [ ] 1.2 Add `ModuleCtx::content()` gated by the `blobs` capability and the contribution validator (duplicates, prefix); prove with `content_accessor_errors_without_blobs_capability` and `duplicate_content_source_fails_startup_naming_both_modules`
- [ ] 1.3 Raise `MODULE_CONTRACT_VERSION` to 1.1.0 and add the WIT `content` interface and `open-content` export to the SDK's WIT documents; prove with `wit_documents_contain_content_interface_at_contract_version` and `cargo semver-checks` reporting a minor change

## 2. Core: object content service

Requires: authorization group 4 ("Check evaluation"), jobs-and-events group 1 ("Contracts in stube-sdk"), core-foundation group 16 ("Household modules: storage and service (`stube-sdk`, `stube-db`)").

- [ ] 2.1 Implement the `Content` service in `stube-blobs` (source lookup, module enablement, household binding) and register it in `stube`; prove with `content_read_unknown_type_is_not_found`, `content_read_of_disabled_module_is_not_found` and `content_read_never_crosses_households`
- [ ] 2.2 Implement actor authorization (principal `view`; job and event actors need a declared subscriber for the type's events); prove with `principal_without_view_gets_not_found`, `job_of_module_without_subscriber_gets_forbidden` and `job_of_subscribing_module_reads_bytes`
- [ ] 2.3 Map source errors and ranges; prove with `range_beyond_size_maps_to_range_not_satisfiable` and `source_internal_error_maps_to_internal`
- [ ] 2.4 Update `.claude/skills/stube-module/SKILL.md` (contribution table gains `ContentSource`, services gain `ctx.content()`) and `.claude/skills/stube-core-extension/SKILL.md` if its patterns list changes; prove with `make spec-check` passing

## 3. Files crate scaffold, manifest and configuration

Requires: core-foundation group 12 ("Module lifecycle in the server (`stube`)"), core-foundation group 3 ("Configuration (`stube`)").

- [ ] 3.1 Create `server/crates/stube-files` (`kind = "module"`), the `files` Cargo feature (default on) in `stube`, and the manifest of design D1; prove with `manifest_declares_capabilities_and_webdav_protocol` and the architecture check passing
- [ ] 3.2 Parse `[modules.files]` including `external_mounts.<id>` with `validate_config` (id syntax, absolute canonical path, `read_only = true`, households list, durations, forbidden overlaps); prove with `writable_mount_fails_validation_naming_key`, `mount_inside_blob_path_fails_validation`, `relative_mount_path_fails_validation` and `missing_mount_path_only_warns`
- [ ] 3.3 Create `server/crates/stube-dav` (`kind = "helper"`) with `Depth`, `Overwrite`, `Destination`, `Timeout` and `If` header parsers; prove with `if_header_parses_tagged_and_untagged_lists`, `destination_rejects_other_host` and `depth_rejects_unknown_values`

## 4. Schema and row-level security

Requires: core-foundation group 8 ("`stube-db`: tenancy and transactions"), core-foundation group 9 ("`stube-db`: startup invariants").

- [ ] 4.1 Add migration `0001_files.sql` (D2) using only `core.enable_tenant_isolation`; prove with the startup invariant check passing and `files_rows_of_other_household_are_invisible` (all five tables)
- [ ] 4.2 Prove constraints with `managed_file_without_blob_is_rejected`, `external_row_without_path_is_rejected`, `trashed_external_row_is_rejected` and `parent_in_other_household_is_rejected_by_fk`
- [ ] 4.3 Prove the name index with `live_siblings_with_same_name_key_conflict` and `trashed_sibling_does_not_block_name`

## 5. Names and tree primitives

- [ ] 5.1 Implement name validation and `name_key` (NFC, case fold); prove with `name_rejects_slash_nul_control_dot_dotdot_and_edge_whitespace`, `nfd_input_is_stored_nfc` and `name_key_folds_case_and_normalization`
- [ ] 5.2 Implement the ancestors query (depth ≤ 64), liveness and breadcrumbs; prove with `node_below_trashed_folder_is_not_live`, `depth_65_is_too_deep` and `breadcrumbs_stop_at_highest_visible_ancestor`
- [ ] 5.3 Implement `on_conflict` resolution (`fail`, `rename`, `replace`); prove with `rename_picks_smallest_free_suffix_before_extension` and `fail_reports_existing_global_id`

## 6. Authorization types and spaces

Requires: authorization group 2 ("Schema compiler, built-ins and configuration"), authorization group 5 ("Consistency, cache, batch and access").

- [ ] 6.1 Contribute the `files/folder`, `files/file` and `files/mount` `AuthzTypeDef`s (D6); prove with `viewer_share_on_folder_grants_view_on_descendants`, `editor_in_shared_space_cannot_share` and `household_admin_can_share_in_shared_space`
- [ ] 6.2 Implement home space creation on first use and the space listing; prove with `first_listing_creates_home_once_under_concurrency`, `link_principal_gets_no_home` and `guest_sees_only_everyone_spaces`
- [ ] 6.3 Implement `POST/PATCH/DELETE /spaces` (manage only, unique names, empty check); prove with `member_cannot_create_shared_space`, `duplicate_space_name_conflicts`, `deleting_non_empty_space_conflicts` and `space_creation_retry_with_same_key_creates_one`

## 7. Listing, stat and folder creation REST

Requires: api-gateway group 3 ("stube-gateway: route table and mounts (scope `server`)"), api-gateway group 11 ("Sealed cursors (scope `server`)"), api-gateway group 2 ("stube-sdk: conditional requests and pagination types (scope `core`)").

- [ ] 7.1 Implement `GET /folders/{id}/children` with sort, order and sealed cursors; prove with `paging_120_children_returns_each_once`, `cursor_of_other_caller_is_validation_error`, `listing_file_is_not_a_folder` and `listing_invisible_folder_is_not_found`
- [ ] 7.2 Implement `GET /nodes/{id}` (ETag, 304), `POST /nodes/stat` (≤ 100) and `GET /nodes/{id}/path`; prove with `stat_if_none_match_returns_304`, `batch_stat_hides_invisible_and_missing_alike` and `batch_stat_over_100_is_validation_error`
- [ ] 7.3 Implement `POST /folders` including `ensure` paths; prove with `ensure_reuses_existing_folders`, `viewer_cannot_create_folder`, `create_folder_retry_returns_stored_response` and `create_folder_key_reuse_with_other_body_is_422`

## 8. Create and replace files from uploads

Requires: blob-storage group 5 ("Reference, release and charges"), blob-storage group 10 ("Resumable uploads: completion and quotas").

- [ ] 8.1 Implement `POST /files` with `Grant::Claim`, media type selection and `on_conflict`; prove with `upload_then_create_references_blob`, `create_with_unclaimed_hash_is_not_found`, `create_without_core_write_scope_is_forbidden` and `create_retry_with_same_key_creates_one_file`
- [ ] 8.2 Implement `PUT /files/{id}/content` and `replace` conflicts (release old blob, bump `content_version`); prove with `replace_releases_previous_blob`, `replace_with_stale_etag_is_412` and `replace_external_file_is_read_only`
- [ ] 8.3 Implement the server-side write helper (`Blobs::put` + `Grant::Receipt`) used by MCP and WebDAV; prove with `server_side_write_over_quota_is_insufficient_storage_and_creates_nothing`

## 9. Downloads and archives

Requires: blob-storage group 6 ("Blob read endpoint and trait read").

- [ ] 9.1 Implement `GET/HEAD /files/{id}/content` for managed files with ranges, `If-Range`, `If-None-Match`, `If-Match`; prove with `range_resume_returns_206_with_content_range`, `if_range_with_old_etag_returns_full_200` and `range_beyond_size_is_416`
- [ ] 9.2 Implement the content safety headers and the inline allow list; prove with `html_is_always_attachment_with_sandbox_csp`, `jpeg_inline_has_nosniff_and_filename_star` and `download_of_invisible_file_is_not_found`
- [ ] 9.3 Implement the streamed ZIP archive with per-entry `view` filtering; prove with `archive_omits_invisible_subfolder`, `archive_uses_zip64_for_large_entries` and `archive_of_invisible_folder_is_not_found`

## 10. Rename, move and copy

Requires: jobs-and-events group 3 ("Enqueue, dedup and fairness").

- [ ] 10.1 Implement `PATCH /nodes/{id}` (ordered row locks, cycle check, depth check, parent tuple swap); prove with `rename_bumps_version`, `move_into_descendant_is_cycle`, `concurrent_opposite_moves_one_wins` and `move_of_folder_does_not_touch_descendant_rows`
- [ ] 10.2 Prove authorization on moves with `move_into_view_only_folder_is_forbidden`, `move_out_of_shared_folder_revokes_sharee_view` and `move_retry_with_same_key_moves_once`
- [ ] 10.3 Implement `POST /nodes/{id}/copy` for files (`Grant::Via`, external via `Blobs::put`) and small folders; prove with `file_copy_shares_blob_without_new_bytes`, `copy_does_not_carry_shares` and `copy_from_invisible_source_is_not_found`
- [ ] 10.4 Implement the `files.copy-tree` job for folders over 500 nodes (batches of 500, resumable); prove with `copy_of_2000_files_returns_202_and_completes`, `copy_tree_job_resumes_after_crash` and `copy_retry_with_same_key_returns_same_job`

## 11. Trash, restore and purge

Requires: jobs-and-events group 6 ("Recurring jobs").

- [ ] 11.1 Implement `DELETE /nodes/{id}` to trash and the trash listing; prove with `trashed_folder_hides_descendants`, `space_root_is_not_trashable`, `trash_without_delete_is_forbidden` and `trash_listing_filters_by_view`
- [ ] 11.2 Implement restore (original parent, fallback to root, `rename` default); prove with `restore_returns_to_original_folder`, `restore_falls_back_to_space_root`, `restore_renames_on_conflict` and `restore_retry_with_same_key_restores_once`
- [ ] 11.3 Implement permanent delete and empty trash (`files.purge`, `remove_object`, blob release, `purging` flag); prove with `permanent_delete_revokes_share_links`, `empty_trash_of_20000_nodes_returns_202_and_hides_items` and `purge_job_resumes_after_crash`
- [ ] 11.4 Implement the `files.trash-retention` recurring job and the setting; prove with `item_older_than_retention_is_purged` and `member_cannot_patch_retention`

## 12. Events and snapshot source

Requires: jobs-and-events group 11 ("Event outbox"), jobs-and-events group 21 ("Snapshot backfill").

- [ ] 12.1 Declare the `EventType`s (client-visible, `view`) and publish them in every mutating transaction with `subject_version` and collection state; prove with `upload_publishes_one_created_event_with_blake3`, `failed_move_publishes_nothing` and `event_stream_hides_private_uploads_from_other_members`
- [ ] 12.2 Implement `files.subtree-sync` (per-file `trashed`/`restored` by current state, version bump, batches); prove with `trashing_folder_emits_trashed_for_each_file`, `trash_then_restore_converges_to_restored` and `subtree_sync_resumes_after_crash`
- [ ] 12.3 Contribute the `SnapshotSource` for `dev.stube.files.file`; prove with `backfill_delivers_all_live_files_before_live_events`, `snapshot_excludes_trashed_files` and `snapshot_pages_are_stable_under_concurrent_inserts`

## 13. Changes sync

Requires: api-gateway group 12 ("Changes (scope `server`)"), api-gateway group 19 ("Permission epoch for /changes (scope `server`)"), authorization group 3 ("Tuple store, RLS and writes").

- [ ] 13.1 Record changes per space for every mutation (node only, cross-space moves as destroyed/created); prove with `upload_and_rename_appear_as_created_and_updated`, `cross_space_move_is_destroyed_and_created` and `trashing_big_folder_records_one_change`
- [ ] 13.2 Implement `GET /spaces/{id}/changes` and the `state` in listings; prove with `changes_of_invisible_space_is_not_found`, `state_before_share_is_410` and `large_copy_never_exceeds_500_changes_per_transaction`
- [ ] 13.3 Implement `FilesChangeFilter` (`visible` = current `view`; `was_visible` = true for existing trashed or moved-out nodes, `check_removed(view)` for deleted ones); prove with `trashed_file_is_destroyed_for_space_member`, `moved_out_file_is_destroyed_for_space_member` and `deleted_file_never_visible_is_not_reported`

## 14. Sharing and link principals

Requires: authorization group 10 ("REST: shares"), authorization group 12 ("Share links: redemption"), identity group 25 ("Share-link tokens").

- [ ] 14.1 Accept link principals on the read routes and refuse them elsewhere; prove with `link_lists_and_downloads_linked_folder`, `link_cannot_reach_sibling`, `link_on_write_route_is_forbidden` and `link_on_spaces_is_forbidden`
- [ ] 14.2 Prove sharing behaviour end to end with `editor_link_is_rejected`, `viewer_link_token_has_files_read_only`, `revoked_link_with_valid_token_is_unauthenticated` and `trash_and_restore_keep_shares`

## 15. Search and activity

Requires: search-and-activity group 4 ("Index submission and drain"), search-and-activity group 12 ("Activity recording and lifecycle").

- [ ] 15.1 Contribute `SearchSource`s and the `files.index` job (text extraction ≤ 1 MiB, facets, `DocumentSource`); prove with `text_file_is_found_by_content`, `invisible_file_never_appears_in_search` and `trashed_subtree_leaves_search`
- [ ] 15.2 Implement `GET /search` with `folder` scoping through the `ancestors` facet; prove with `search_below_folder_returns_only_descendants` and `search_below_invisible_folder_is_not_found`
- [ ] 15.3 Record activities for user actions only; prove with `upload_records_create_activity_visible_to_viewers`, `move_records_origin_and_target` and `scan_records_no_activity`

## 16. Resolver, client surface, settings and member departure

Requires: core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"), core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)").

- [ ] 16.1 Contribute `ObjectResolver`s for file, folder and mount; prove with `resolve_pdf_returns_title_mime_and_deep_link`, `resolve_trashed_node_is_not_found` and `resolve_invisible_file_is_not_found`
- [ ] 16.2 Contribute `ClientSurface` and `SettingsSchema`; prove with `household_modules_listing_contains_files_surface` and `retention_zero_is_validation_error`
- [ ] 16.3 Implement the `files.member-removed` subscriber (home hand-over, WebDAV locks); prove with `departed_members_home_goes_to_household_owner`, `departed_member_cannot_reach_former_home` and `other_members_do_not_see_handed_over_home`

## 17. Export and purge

Requires: core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)"), core-foundation group 18 ("Module data purge (`stube`)").

- [ ] 17.1 Contribute the `Exporter` (household and account targets, `files/index.json`, no external content, no trash); prove with `household_export_contains_original_bytes_under_space_paths`, `account_export_contains_only_home` and `export_index_lists_mounts_without_host_paths`
- [ ] 17.2 Prove the default purge with `module_purge_deletes_all_files_rows_of_household` and `module_purge_leaves_mount_directory_untouched`

## 18. MCP read tools and resource

Requires: mcp-host group 5 ("Tool pipeline"), mcp-host group 6 ("Core tools and parity harness"), mcp-host group 11 ("Resources and prompts").

- [ ] 18.1 Add `files_list_spaces`, `files_list`, `files_stat`, `files_search` and `files_list_trash` with `ParityCase`s; prove with the parity runner and `files_list_without_view_is_not_found_over_mcp`
- [ ] 18.2 Add `files_read` (text, base64, 1 MiB limit) and the `files/file` `ResourceSpec` (4 MiB); prove with `files_read_text_matches_rest_download`, `files_read_over_limit_is_payload_too_large` and `resource_read_without_view_is_invalid_params_not_found`

## 19. MCP mutating tools

Requires: mcp-host group 9 ("Confirmation of destructive tools"), mcp-host group 10 ("Idempotency over MCP").

- [ ] 19.1 Add `files_create_folder`, `files_write`, `files_move`, `files_copy`, `files_trash` and `files_restore` with `ParityCase`s; prove with the parity runner, `files_write_over_quota_is_insufficient_storage` and `files_write_retry_with_same_idempotency_key_creates_one_file`
- [ ] 19.2 Add `files_delete_permanently` and `files_empty_trash` (destructive, `DeletesData`); prove with `empty_trash_without_elicitation_requires_confirmation` and `confirmed_permanent_delete_matches_rest`
- [ ] 19.3 Prove the parity coverage test lists every Files tool and that `extra_scopes` equal the REST routes'

## 20. WebDAV XML helpers

- [ ] 20.1 Add PROPFIND, PROPPATCH and LOCK request parsing to `stube-dav` (bounded XML size and depth, no external entities); prove with `propfind_parses_allprop_propname_and_prop`, `xml_with_doctype_is_rejected` and `xml_over_1_mib_is_rejected`
- [ ] 20.2 Add the multistatus and `DAV:error` writers; prove with `multistatus_escapes_hrefs_and_names` and `error_body_contains_precondition_element`

## 21. WebDAV read methods

Requires: api-gateway group 3 ("stube-gateway: route table and mounts (scope `server`)"), identity group 15 ("Personal access tokens and app passwords").

- [ ] 21.1 Register `ProtocolSpec`s under `/dav/files/` with `Bearer | AppPassword` and raw errors; implement the layout and `OPTIONS`; prove with `options_advertises_dav_1_2_and_ms_author_via` and `unknown_app_password_is_401_with_basic_and_bearer_challenges`
- [ ] 21.2 Implement `PROPFIND` (Depth 0/1, live and dead properties, `stube:id`), refusing infinity; prove with `depth_1_lists_visible_children_with_rest_etags`, `depth_infinity_is_403_propfind_finite_depth` and `propfind_on_invisible_space_is_404`
- [ ] 21.3 Implement `GET`/`HEAD` through the REST download path; prove with `dav_get_range_matches_rest_range` and `dav_on_disabled_module_is_404`

## 22. WebDAV write methods

- [ ] 22.1 Implement `PUT` (streamed `Blobs::put`, create or replace, `If-Match`, `If-None-Match: *`) and `MKCOL`; prove with `put_creates_file_visible_over_rest`, `put_by_viewer_is_403`, `put_over_quota_is_507`, `mkcol_with_missing_parent_is_409` and `read_only_app_password_cannot_mkcol`
- [ ] 22.2 Implement `DELETE` (to trash), `MOVE` and `COPY` with `Destination` and `Overwrite`; prove with `move_overwrite_f_onto_existing_is_412`, `move_overwrite_t_trashes_target`, `foreign_destination_is_502` and `copy_over_10000_nodes_is_refused_before_copying`
- [ ] 22.3 Implement `PROPPATCH` with dead properties; prove with `proppatch_stores_dead_property_and_refuses_live`, `proppatch_over_64_properties_is_refused` and `repeated_put_with_idempotency_key_header_is_ignored`

## 23. WebDAV locks

- [ ] 23.1 Implement `LOCK`/`UNLOCK`, lock-null creation, `lockdiscovery` and `If` evaluation; prove with `lock_put_with_token_unlock_succeeds`, `put_without_token_on_locked_file_is_423`, `lock_on_unmapped_url_creates_empty_file` and `viewer_cannot_lock`
- [ ] 23.2 Enforce locks for REST and MCP writes and sweep expired locks; prove with `rest_rename_of_file_locked_by_other_account_is_files_locked`, `lock_owner_rest_write_passes` and `expired_lock_no_longer_blocks_writes`
- [ ] 23.3 Add client interop tests from recorded request transcripts (Finder, Windows Mini-Redirector, GNOME gvfs, rclone); prove with `finder_transcript_round_trip`, `windows_transcript_round_trip`, `gvfs_transcript_round_trip` and `rclone_transcript_round_trip`

## 24. External mounts: safe opener

- [ ] 24.1 Implement `ExternalFs` on Linux with `openat2` (`RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS`, optional `RESOLVE_NO_XDEV`) and the component-wise fallback; prove with `symlink_component_is_not_followed`, `dotdot_component_is_rejected_before_syscall`, `symlink_swapped_in_after_scan_is_not_found` and `bind_mount_crossing_is_refused_with_one_filesystem`
- [ ] 24.2 Verify `(dev, ino)` after open and queue targeted rescans on mismatch; prove with `replaced_inode_returns_not_found_and_queues_rescan` and `opener_never_opens_for_writing` (seccomp-free check: all open flags asserted read-only)
- [ ] 24.3 Implement external downloads and copies through the opener and the `ContentSource` for `files/file`; prove with `external_download_supports_ranges`, `copy_external_into_home_creates_blob` and `photos_style_job_reads_external_file_via_ctx_content`

## 25. External mounts: attach and administration

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)").

- [ ] 25.1 Implement `GET /mounts/available`, `POST /mounts`, `GET /mounts`, `GET /mounts/{id}`; prove with `attach_creates_folder_and_starts_scan`, `attach_of_mount_not_allowed_for_household_is_not_found`, `member_cannot_attach`, `second_attach_is_already_attached` and `responses_never_contain_host_path`
- [ ] 25.2 Prove retries with `attach_retry_with_same_key_creates_one_attachment`
- [ ] 25.3 Make external nodes read-only across REST, MCP and WebDAV; prove with `rename_external_file_is_read_only`, `trash_external_file_is_read_only`, `move_out_of_mount_is_read_only` and `dav_put_into_mount_is_403`

## 26. External mounts: scanning

- [ ] 26.1 Implement `files.mount-scan` (walk, skip symlinks, special files, other filesystems and non-UTF-8 names, batches of 500, resumable); prove with `scan_creates_rows_without_blobs_and_created_events`, `scan_skips_symlink_to_etc`, `scan_skips_fifo_and_device_nodes` and `scan_resumes_after_crash_without_duplicates`
- [ ] 26.2 Detect changes and moves (`content_version`, inode-based moves); prove with `overwritten_file_emits_updated_content`, `renamed_on_host_emits_moved_with_same_id` and `removed_on_host_emits_deleted`
- [ ] 26.3 Implement `POST /mounts/{id}/scan` and the periodic scheduler; prove with `member_cannot_rescan`, `rescan_retry_with_same_key_queues_one_job` and `scan_interval_elapsed_enqueues_scan`

## 27. External mounts: watching, loss and detach

- [ ] 27.1 Implement the inotify watcher with debouncing, `ENOSPC` degradation and re-arming on `module.enabled`; prove with `new_file_appears_within_a_minute_with_inotify`, `watch_limit_falls_back_to_periodic_and_sets_metric` and `watcher_rearms_after_module_enabled`
- [ ] 27.2 Implement the root check, `unavailable` state, recovery and `accept_new_root`; prove with `unmounted_dataset_marks_unavailable_without_deletes`, `unavailable_download_is_503_with_retry_after`, `root_with_new_identity_waits_for_admin` and `returning_root_triggers_full_scan`
- [ ] 27.3 Implement the mass-removal guard and confirmation; prove with `removing_60_percent_holds_removals`, `confirm_with_wrong_count_is_removal_count_changed` and `member_cannot_confirm_removals`
- [ ] 27.4 Implement detach and configuration-change handling; prove with `detach_deletes_rows_with_events_and_keeps_host_dir`, `detach_retry_with_same_key_returns_same_job` and `household_removed_from_allow_list_becomes_unavailable`

## 28. Web UI: bundle, views and live updates

Requires: jobs-and-events group 16 ("SSE stream basics").
Also requires: client-architecture, planned groups "Module UI contract and TypeScript SDK" and "Module bundle serving and manifest endpoint".

- [ ] 28.1 Scaffold the Files bundle (Svelte 5, Vite, TypeScript) implementing `mount(el, ctx)`, embedded in the crate and served under `/ui/modules/files/<hash>.js`; prove with `two_windows_keep_independent_state` and `bundle_route_404_when_module_disabled`
- [ ] 28.2 Build the sidebar, breadcrumbs, virtualised list and grid, details panel and empty/loading/error states with design tokens; prove with component tests `list_renders_10000_rows_virtualised`, `error_state_shows_problem_title` and `dot_files_hidden_unless_show_hidden`
- [ ] 28.3 Refresh from `StateChange` and `/changes`, and render unavailable mounts and held removals; prove with `remote_upload_appears_without_reload` and `unavailable_mount_shows_banner`

## 29. Web UI: upload, drag and drop, keyboard

Also requires: client-architecture, planned groups "Module UI contract and TypeScript SDK" and "Window manager, dock and notifications tray".

- [ ] 29.1 Implement drop, picker and paste of files and folders, folder creation and the resumable upload queue as a background surface (3 parallel, BLAKE3 in a worker, pause, resume, retry, cancel); prove with `dropped_folder_tree_is_recreated`, `interrupted_upload_resumes_from_server_offset`, `queue_survives_window_close` and `quota_error_pauses_queue`
- [ ] 29.2 Implement drag between windows with `application/x-stube-object`; prove with `drag_between_windows_moves_files` and `ctrl_drop_of_files_id_from_other_module_copies`
- [ ] 29.3 Implement the keyboard model and accessible names; prove with `f2_renames_and_keeps_focus`, `type_ahead_focuses_match`, `f6_cycles_regions` and an axe accessibility check without violations

## 30. Web UI: open-with, sharing, link mode, phone layout

Also requires: client-architecture, planned groups "Module UI contract and TypeScript SDK" and "Public share page and mobile collapse".

- [ ] 30.1 Implement open-object dispatch, the "Open with" menu and the built-in viewer (text, PDF, image, audio, video, download otherwise); prove with `opening_audio_delegates_to_music`, `unknown_type_offers_download_only`
- [ ] 30.2 Implement the sharing panel through `/api/v1/shares` and `/api/v1/share-links`; prove with `create_link_shows_url_once` and `share_actions_hidden_without_share_permission`
- [ ] 30.3 Implement link mode and the phone layout; prove with `link_mode_is_read_only_rooted_at_link` and `phone_back_returns_to_parent_with_scroll_position`

## 31. OpenAPI and Dart client

Requires: api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)").

- [ ] 31.1 Document every REST route with `utoipa` operations and components; prove with the gateway's route/document parity check and `make api-check` failing before regeneration
- [ ] 31.2 Regenerate `server/openapi.json` and the Dart `stube_api` client, and update `stube_core` call sites if any; prove with `make api-check` passing
- [ ] 31.3 Update `.claude/skills/stube-module/SKILL.md` with the Files module as the reference example (WebDAV via `stube-dav`, external content via `ContentSource`); prove with `make spec-check` passing

## 32. Integration and verification

- [ ] 32.1 Add an end-to-end test: upload, share, link download, WebDAV read, trash, restore, export; prove with `files_end_to_end_family_flow`
- [ ] 32.2 Run `make check` and fix every finding
- [ ] 32.3 Run the project `verify` skill against a throwaway server with Files enabled and one external mount, and record the result in the PR
