# Tasks

Each numbered group is one PR of under ~500 changed lines. Test names are the failing tests written first. Integration tests run against the `stube-db` Postgres harness, a temporary-directory blob backend and temporary directories for external mounts. Parity tests use mcp-host's `ParityCase` harness. Groups 1–2 and 33–35 extend the SDK and the core (scopes `sdk`, `core`, `server`); all other groups are module work (scope `files`) except groups 28–30 (`ui`) and group 31 (`sdk`, `ci`). Groups that cite a later group of this change (33–35) land after it. A `TODO-REQUIRES:` line names a group another change is adding and that is not on `origin` yet; it becomes a `Requires:` line once that group exists.

## 1. SDK: object content contract

Requires: core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)"), core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)"), blob-storage group 1 ("Contract types in stube-sdk").

- [x] 1.1 Add `stube_sdk::content` (`ContentMeta`, `ContentRead`, `ContentSource` contribution keyed by object type, `Content` trait), all `#[non_exhaustive]` with constructors; prove with `content::tests::source_key_is_object_type` and `content_source_for_foreign_prefix_is_rejected`
- [x] 1.2 Add `ModuleCtx::content()` gated by the `blobs` capability and the contribution validator (duplicates, prefix); prove with `content_accessor_errors_without_blobs_capability` and `duplicate_content_source_fails_startup_naming_both_modules`
- [x] 1.3 Add the WIT `content` interface and `open-content` export to the SDK's WIT documents at `MODULE_CONTRACT_VERSION`, which stays 1.0.0 until the first release (`stube-sdk` `module.rs`: changes before that release do not bump it; `make semver` skips until a release tag exists); prove with `wit_documents_contain_content_interface_at_contract_version`

## 2. Core: object content service

Requires: authorization group 4 ("Check evaluation"), jobs-and-events group 1 ("Contracts in stube-sdk"), core-foundation group 16 ("Household modules: storage and service (`stube-sdk`, `stube-db`)").

- [x] 2.1 Implement the `Content` service in `stube-blobs` (source lookup, module enablement, household binding) and register it in `stube`; prove with `content_read_unknown_type_is_not_found`, `content_read_of_disabled_module_is_not_found` and `content_read_never_crosses_households`
- [x] 2.2 Implement actor authorization (principal `view`; job and event actors need a declared subscriber for the type's events); prove with `principal_without_view_gets_not_found`, `job_of_module_without_subscriber_gets_forbidden` and `job_of_subscribing_module_reads_bytes`
- [x] 2.3 Map source errors and ranges; prove with `range_beyond_size_maps_to_range_not_satisfiable` and `source_internal_error_maps_to_internal`
- [x] 2.4 Update `.claude/skills/stube-module/SKILL.md` (contribution table gains `ContentSource`, services gain `ctx.content()`) and `.claude/skills/stube-core-extension/SKILL.md` if its patterns list changes; prove with `make spec-check` passing

## 3. Files crate scaffold, manifest and configuration

Requires: core-foundation group 12 ("Module lifecycle in the server (`stube`)"), core-foundation group 3 ("Configuration (`stube`)").

- [x] 3.1 Create `server/crates/stube-files` (`kind = "module"`), the `files` Cargo feature (default on) in `stube`, and the manifest of design D1; prove with `manifest_declares_provided_capabilities` and the architecture check passing (capabilities and the `webdav` protocol are added by the group that first uses them, design D1)
- [x] 3.2 Parse `[modules.files]` including `external_mounts.<id>` with `validate_config` (id syntax, absolute canonical path, `read_only = true`, households list, durations, forbidden overlaps); prove with `writable_mount_fails_validation_naming_key`, `mount_inside_blob_path_fails_validation`, `relative_mount_path_fails_validation` and `missing_mount_path_only_warns`
- [x] 3.3 Add `Depth`, `Overwrite`, `Destination`, `Timeout` and `If` header parsers to `stube-dav`; prove with `if_header_parses_tagged_and_untagged_lists`, `destination_rejects_other_host`, `destination_accepts_same_host_files_path`, `depth_rejects_unknown_values` and `overwrite_and_timeout_parse_protocol_values`

## 4. Schema and row-level security

Requires: core-foundation group 8 ("`stube-db`: tenancy and transactions"), core-foundation group 9 ("`stube-db`: startup invariants").

- [x] 4.1 Add migration `0001_files.sql` (D2) using only `core.enable_tenant_isolation`; prove with the startup invariant check passing and `files_rows_of_other_household_are_invisible` (all five tables)
- [x] 4.2 Prove constraints with `managed_file_without_blob_is_rejected`, `external_row_without_path_is_rejected`, `trashed_external_row_is_rejected` and `parent_in_other_household_is_rejected_by_fk`
- [x] 4.3 Prove the name index with `live_siblings_with_same_name_key_conflict` and `trashed_sibling_does_not_block_name`

## 5. Names and tree primitives

- [x] 5.1 Implement name validation and `name_key` (NFC, case fold); prove with `name_rejects_slash_nul_control_dot_dotdot_and_edge_whitespace`, `nfd_input_is_stored_nfc` and `name_key_folds_case_and_normalization`
- [x] 5.2 Implement the ancestors query (depth ≤ 32), liveness and the `visible_path` helper (D27) used by breadcrumbs, stat, trash and the resolver; prove with `node_below_trashed_folder_is_not_live`, `depth_33_is_too_deep`, `breadcrumbs_stop_at_highest_visible_ancestor`, `stat_parent_is_null_when_parent_invisible` and `resolver_subtitle_omits_invisible_ancestors`
- [x] 5.3 Implement `on_conflict` resolution (`fail`, `rename`, `replace`); prove with `rename_picks_smallest_free_suffix_before_extension` and `fail_reports_existing_global_id`

## 6. Authorization types and spaces

Requires: authorization group 2 ("Schema compiler, built-ins and configuration"), authorization group 5 ("Consistency, cache, batch and access").

- [x] 6.1 Contribute the `files/folder`, `files/file` and `files/mount` `AuthzTypeDef`s (D6); prove with `viewer_share_on_folder_grants_view_on_descendants`, `editor_in_shared_space_cannot_share` and `household_admin_can_share_in_shared_space`
- [x] 6.2 Implement home space creation on first use and the space listing; prove with `first_listing_creates_home_once_under_concurrency`, `link_principal_gets_no_home` and `guest_sees_only_everyone_spaces`
- [x] 6.3 Implement `POST/PATCH/DELETE /spaces` (manage only, unique names, empty check); prove with `member_cannot_create_shared_space`, `duplicate_space_name_conflicts`, `deleting_non_empty_space_conflicts` and `space_creation_retry_with_same_key_creates_one`

## 7. Listing, stat and folder creation REST

Requires: api-gateway group 3 ("stube-gateway: route table and mounts (scope `server`)"), api-gateway group 11 ("Sealed cursors (scope `server`)"), api-gateway group 2 ("stube-sdk: conditional requests and pagination types (scope `core`)").

- [x] 7.1 Implement `GET /folders/{id}/children` with sort, order and sealed cursors; prove with `paging_120_children_returns_each_once`, `cursor_of_other_caller_is_validation_error`, `listing_file_is_not_a_folder` and `listing_invisible_folder_is_not_found`
- [x] 7.2 Implement `GET /nodes/{id}` (ETag, 304), `POST /nodes/stat` (≤ 100) and `GET /nodes/{id}/path`; prove with `stat_if_none_match_returns_304`, `batch_stat_hides_invisible_and_missing_alike` and `batch_stat_over_100_is_validation_error`
- [x] 7.3 Implement `POST /folders` including `ensure` paths; prove with `ensure_reuses_existing_folders`, `viewer_cannot_create_folder`, `create_folder_retry_returns_stored_response` and `create_folder_key_reuse_with_other_body_is_422`

## 8. Create and replace files from uploads

Requires: blob-storage group 5 ("Reference, release and charges"), blob-storage group 10 ("Resumable uploads: completion and quotas").

- [x] 8.1 Implement `POST /files` with `Grant::Claim`, media type selection and `on_conflict`; prove with `upload_then_create_references_blob`, `create_with_unclaimed_hash_is_not_found`, `create_without_core_write_scope_is_forbidden` and `create_retry_with_same_key_creates_one_file`
- [x] 8.2 Implement `PUT /files/{id}/content` and `replace` conflicts (release old blob, bump `content_version`); prove with `replace_releases_previous_blob`, `replace_with_stale_etag_is_412` and `replace_external_file_is_read_only`
- [x] 8.3 Implement the server-side write helper (`Blobs::put` + `Grant::Receipt`) used by MCP and WebDAV; prove with `server_side_write_over_quota_is_insufficient_storage_and_creates_nothing`

## 9. Downloads and archives

Requires: blob-storage group 6 ("Blob read endpoint and trait read").

- [x] 9.1 Implement `GET/HEAD /files/{id}/content` for managed files with ranges, `If-Range`, `If-None-Match`, `If-Match`; prove with `range_resume_returns_206_with_content_range`, `if_range_with_old_etag_returns_full_200` and `range_beyond_size_is_416`
- [x] 9.2 Implement the content safety headers and the inline allow list; prove with `html_is_always_attachment_with_sandbox_csp`, `jpeg_inline_has_nosniff_and_filename_star` and `download_of_invisible_file_is_not_found`
- [x] 9.3 Implement the streamed ZIP archive with per-entry `view` filtering; prove with `archive_omits_invisible_subfolder`, `archive_sizes_follow_the_blob_not_the_catalogue`, `archive_of_invisible_folder_is_not_found`, `a_streamed_entry_is_described_the_same_in_every_place`, `archive_preserves_utf8_and_percent_in_managed_names`, `archive_report_avoids_existing_managed_name`, `binary_response_generates_streamed_bytes_method`, `get_stream_returns_binary_bytes_without_json_decoding` and `retry_after_dropped_response_stream_reuses_key`
- [x] 9.4 Register the managed `files/file` content source for cross-module readers, including queue-only workers. Preserve the content timestamp across metadata edits and advance it on byte changes. Prove with `managed_content_reads_the_authorized_revision` and `media_worker_reads_source_without_a_files_queue`. Extend it to external files in 24.3.

## 10. Rename, move and copy

Requires: jobs-and-events group 3 ("Enqueue, dedup and fairness"), files group 34 ("Core: writes from job and event scopes").

- [x] 10.1 Implement `PATCH /nodes/{id}` (ordered row locks, cycle check, depth check, parent tuple swap); prove with `rename_bumps_version`, `move_into_descendant_is_cycle`, `concurrent_opposite_moves_one_wins` and `move_of_folder_does_not_touch_descendant_rows`
- [x] 10.2 Prove authorization on moves with `move_into_view_only_folder_is_forbidden`, `move_out_of_shared_folder_revokes_sharee_view` and `move_retry_with_same_key_moves_once`
- [x] 10.3 Implement `POST /nodes/{id}/copy` for managed files (`Grant::Via`) and small folders; reject a small folder copy containing external descendants until task 24.3 adds safe-opener support; prove with `file_copy_shares_blob_without_new_bytes`, `copy_does_not_carry_shares`, `copy_from_invisible_source_is_not_found`, `copy_retry_with_same_key_returns_same_node`, `copy_into_view_only_folder_is_forbidden`, `copy_folder_with_external_descendant_is_read_only` and `small_folder_copy_completes_in_request`
- [x] 10.4 Implement the `files.copy-tree` job for folders over 500 nodes (batches of 500, resumable) and retain its context in workers; prove with `copy_of_2000_files_returns_202_and_completes`, `copy_tree_job_retries_committed_batch_without_duplicates`, `copy_tree_job_runs_after_worker_context_ready`, `copy_retry_with_same_key_returns_same_job`, `large_copy_completes_nested_tree_after_short_batch`, `large_copy_does_not_restore_trashed_descendants`, `large_copy_skips_external_descendants_attached_after_acceptance` and `large_copy_does_not_skip_unmapped_same_name_destination`
- [x] 10.5 Persist the caller’s authorized source set for queued copies and recheck source and destination access at execution. Prove with `queued_copy_excludes_later_children`, `queued_copy_stops_after_view_revocation`, `queued_copy_stops_after_edit_revocation`, and `queued_copy_rejects_legacy_payload`.

## 11. Trash, restore and purge

Requires: jobs-and-events group 6 ("Recurring jobs"), files group 34 ("Core: writes from job and event scopes").

- [x] 11.1 Implement `DELETE /nodes/{id}` to trash and the trash listing with `original_ancestor_ids`; prove with `trashed_folder_hides_descendants`, `space_root_is_not_trashable`, `trash_without_delete_is_forbidden`, `trash_listing_filters_by_view`, `trash_listing_distinguishes_same_name_ancestor_paths`, `trash_listing_cuts_original_path_at_invisible_folders` and `trash_listing_hides_invisible_immediate_parent`
- [x] 11.2 Implement restore (original parent, fallback to root, `rename` default); prove with `restore_returns_to_original_folder`, `restore_falls_back_to_space_root`, `restore_renames_on_conflict` and `restore_retry_with_same_key_restores_once`
- [x] 11.3 Implement permanent delete and empty trash (`files.purge`, `remove_object`, blob release, `purging` flag); prove with `permanent_delete_revokes_share_links`, `empty_trash_of_20000_nodes_returns_202_and_hides_items` and `purge_job_resumes_after_crash`
- [x] 11.4 Implement the `files.trash-retention` recurring job and the setting; prove with `item_older_than_retention_is_purged` and `member_cannot_patch_retention`

## 12. Events and snapshot source

Requires: jobs-and-events group 11 ("Event outbox"), jobs-and-events group 21 ("Snapshot backfill").

- [x] 12.1 Declare the `EventType`s (not client-visible, `view`) and publish them in every mutating transaction with `subject_version` and collection state; prove with `file_event_types_are_not_client_visible`, `upload_publishes_one_created_event_with_blake3`, `failed_move_publishes_nothing` and `event_stream_hides_private_uploads_from_other_members` (amended: no Files type is client-visible at all — the permission is `view` in design D10 but the data holds paths — so the last test pins the declaration the SSE hub of jobs-and-events group 16 filters on; job-scope transactions publish no collection state, as D10 now says)
- [x] 12.2 Implement `files.subtree-sync` (per-file `trashed`/`restored` by current state, version bump, batches); prove with `trashing_folder_emits_trashed_for_each_file`, `trash_then_restore_converges_to_restored`, `subtree_sync_tells_of_a_change_that_is_still_open`, `subtree_sync_tells_of_a_file_trashed_meanwhile`, `subtree_sync_holds_nothing_while_it_waits`, `a_permanent_delete_names_the_version_a_running_sync_gave_the_file` and `subtree_sync_resumes_after_crash`
- [x] 12.3 Contribute the `SnapshotSource` for `dev.stube.files.file`; prove with `backfill_delivers_all_live_files_before_live_events`, `snapshot_excludes_trashed_files` and `snapshot_pages_are_stable_under_concurrent_inserts`

## 13. Changes sync

Requires: api-gateway group 12 ("Changes (scope `server`)"), api-gateway group 19 ("Permission epoch for /changes (scope `server`)"), authorization group 3 ("Tuple store, RLS and writes").

- [x] 13.1 Record changes per space: `changes::record` is the one call a mutating transaction makes, node only, a cross-space move as `destroyed` in the old and `created` in the new collection, at most 500 entries per transaction; prove with `created_and_updated_are_recorded_in_the_space_collection`, `cross_space_move_is_destroyed_and_created` and `trashing_big_folder_records_one_change` (amended: the upload, move and trash routes are groups 8, 10 and 11 and call this recorder; their own tests carry the wiring)
- [x] 13.2 Implement `GET /spaces/{id}/changes` and the `state` in the space and folder listings; prove with `changes_of_invisible_space_is_not_found`, `state_before_share_is_410`, `folder_listing_carries_the_space_state` and `large_copy_never_exceeds_500_changes_per_transaction`
- [x] 13.3 Implement `FilesChangeFilter` (`visible` = current `view`; `was_visible` = true for existing trashed or moved-out nodes, `check_removed(view)` for deleted ones); prove with `trashed_file_is_destroyed_for_space_member`, `moved_out_file_is_destroyed_for_space_member` and `deleted_file_never_visible_is_not_reported`

## 14. Sharing and link principals

Requires: authorization group 10 ("REST: shares"), authorization group 12 ("Share links: redemption"), identity group 25 ("Share-link tokens").

- [x] 14.1 Accept link principals on the read routes and refuse them elsewhere; prove with `link_lists_and_downloads_linked_folder`, `link_cannot_reach_sibling`, `link_on_write_route_is_forbidden` and `link_on_spaces_is_forbidden`
- [x] 14.2 Prove sharing behaviour end to end with `editor_link_is_rejected`, `viewer_link_token_has_files_read_only`, `revoked_link_with_valid_token_is_unauthenticated` and `trash_and_restore_keep_shares`

## 15. Search and activity

Requires: search-and-activity group 4 ("Index submission and drain"), search-and-activity group 12 ("Activity recording and lifecycle").

- [x] 15.1 Contribute `SearchSource`s and the `files.index` job (managed text extraction ≤ 1 MiB, facets, `DocumentSource`; external content waits for task 24.3's safe reads); prove with `text_file_is_found_by_content`, `invisible_file_never_appears_in_search`, `trashed_subtree_leaves_search`, `nested_folders_leave_and_return_with_their_ancestor`, `individually_trashed_descendant_stays_out_after_ancestor_restore`, `empty_text_file_is_searchable_by_title` and `hosts_in_one_process_index_their_own_files`
- [x] 15.2 Implement `GET /search` with `folder` scoping by ancestor filtering of core hits (bounded scan, `truncated`), and index no paths or ancestor IDs; prove with `search_below_folder_returns_only_descendants`, `search_below_invisible_folder_is_not_found`, `bounded_scan_marks_page_truncated` and `search_never_reveals_invisible_ancestor_names_or_ids`
- [ ] 15.3 Record activities for user actions only; prove with `upload_records_create_activity_visible_to_viewers`, `move_records_origin_and_target` and `scan_records_no_activity`

## 16. Resolver, client surface, settings and member departure

Requires: core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"), core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)").

- [x] 16.1 Contribute `ObjectResolver`s for file, folder and mount; prove with `resolve_pdf_returns_title_mime_and_deep_link`, `resolve_trashed_node_is_not_found` and `resolve_invisible_file_is_not_found`
- [ ] 16.2 Contribute `ClientSurface` and `SettingsSchema`; prove with `household_modules_listing_contains_files_surface` and `retention_zero_is_validation_error`
- [ ] 16.3 On hold, do not build: see `photos-family-albums` design, "Decisions of 2026-12-23". Implement the `files.member-removed` subscriber (home hand-over, WebDAV locks); prove with `departed_members_home_goes_to_household_owner`, `departed_member_cannot_reach_former_home` and `other_members_do_not_see_handed_over_home`
- [x] 16.4 Put the visible folder path in the resolver subtitle, as D17 says, with one ancestor query and one permission check for all IDs; prove with `an_own_file_three_folders_deep_shows_its_whole_path`, `in_a_shared_folder_no_name_above_the_share_shows`, `a_single_shared_file_has_no_subtitle`, `a_group_space_is_named_only_to_who_may_view_its_root`, `a_mount_and_its_files_show_no_name_above_a_share`, `hits_resolved_together_keep_their_own_paths` and `a_file_below_a_trashed_folder_does_not_resolve`

## 17. Export and purge

Requires: core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)"), core-foundation group 18 ("Module data purge (`stube`)"), identity group 28 ("Household purge and hard delete").

- [ ] 17.1 Contribute the `Exporter` (household and account targets, `files/index.json`, no external content, no trash); prove with `household_export_contains_original_bytes_under_space_paths`, `account_export_contains_only_home`, `export_index_lists_mounts_without_host_paths` and `username_with_separators_cannot_escape_files_dir`
- [ ] 17.2 Prove the default purge with `module_purge_deletes_all_files_rows_of_household` and `module_purge_leaves_mount_directory_untouched`
- [ ] 17.3 Amend identity's household hard-delete job (D20, F34): before deleting the `core.households` row, run every compiled-in module's `PurgeHook` or default purge in host-minted `HouseholdTx`s for that household, in batches, and delete the row only when every module schema is empty for it; prove with `hard_delete_removes_files_rows_before_household_row`, `hard_delete_resumes_module_purge_after_crash` and `hard_delete_leaves_other_households_rows`

## 18. MCP read tools

Requires: files group 9 ("Downloads and archives"), mcp-host group 5 ("Tool pipeline"), mcp-host group 6 ("Core tools and parity harness").

18.2 can land independently of export and purge (17) and the other tools. The managed download and its view check shipped in 9.1–2. The catalog, approval snapshot, provenance and parity fixture shipped in mcp-host 5–6. See `private_copy_listing_matches_rest_and_mcp` for the existing `files_list` proof. Resource dispatch is a separate dependency for 18.3 only.

- [x] 18.1a Add `files_list_trash` with REST/MCP parity tests, optional Home default and schema naming the source space UUID; prove with `files_list_trash_matches_rest_with_pages`, `files_list_trash_without_view_is_not_found`, `files_list_trash_works_with_read_only_scope` and `files_list_trash_defaults_to_own_home_with_only_file_trashed`
- [ ] 18.1b Add `files_list_spaces`, `files_stat` and `files_search` with `ParityCase`s; prove with the parity runner and `files_list_without_view_is_not_found_over_mcp`. `files_list_spaces` carries each shared space's `audience` as `GET /spaces` does; the tool does not exist yet
- [x] 18.2 Add `files_read` (text, base64, 1 MiB limit); prove with `files_read_text_matches_rest_download` and `files_read_over_limit_is_payload_too_large`
- [x] 18.3 Requires the registered module read dispatch in mcp-host 11.1. Add the `files/file` `ResourceSpec` (4 MiB); prove with `resource_read_without_view_is_invalid_params_not_found` and `resource_read_matches_rest_download`

## 19. MCP mutating tools

Requires: mcp-host group 9 ("Confirmation of destructive tools"), mcp-host group 10 ("Idempotency over MCP").

- [x] 19.1a Add `files_restore` with REST/MCP parity tests, always-confirm approval and its target resolver; prove with `files_restore_matches_rest_for_file_and_folder`, `files_restore_explicit_parent_and_conflict_rename`, `files_restore_without_delete_or_edit_is_forbidden`, `files_restore_without_target_edit_is_forbidden`, `files_restore_needs_write_scope`, `files_restore_replays_once_and_hides_revoked_result`, `files_restore_requires_confirmation_and_names_destinations`, `files_restore_approval_fallback_and_long_names`, `files_restore_confirmation_re_resolves_parent_and_edit`, `files_restore_approval_invariant_for_hidden_original_parent`, `restore_approval_explicit_hidden_ancestor_is_invariant`, `restore_approval_shared_space_fallback_keeps_long_name`, `restore_approval_names_visible_item_and_destination`, `restore_approval_hides_invisible_names` and `restore_approval_bounds_long_unicode_names`
- [ ] 19.1b Add `files_create_folder`, `files_write`, `files_move`, `files_copy` and `files_trash` with `ParityCase`s; prove with the parity runner, `files_write_over_quota_is_insufficient_storage` and `files_write_retry_with_same_idempotency_key_creates_one_file`
- [ ] 19.2 Add `files_delete_permanently` and `files_empty_trash` (destructive, `DeletesData`); prove with `empty_trash_without_elicitation_requires_confirmation` and `confirmed_permanent_delete_matches_rest`
- [ ] 19.3 Prove the parity coverage test lists every Files tool and that `extra_scopes` equal the REST routes'

## 20. WebDAV XML helpers

- [x] 20.1 Add PROPFIND, PROPPATCH and LOCK request parsing to `stube-dav` (bounded XML size and depth, no external entities); prove with `propfind_parses_allprop_propname_and_prop`, `xml_with_doctype_is_rejected` and `xml_over_1_mib_is_rejected`
- [x] 20.2 Add the multistatus and `DAV:error` writers; prove with `multistatus_escapes_hrefs_and_names` and `error_body_contains_precondition_element`

## 21. WebDAV read methods

Requires: api-gateway group 3 ("stube-gateway: route table and mounts (scope `server`)"), identity group 15 ("Personal access tokens and app passwords").

- [x] 21.1 Register `ProtocolSpec`s under `/dav/files/` with `Bearer | AppPassword` and raw errors; implement the layout and `OPTIONS`; prove with `options_advertises_dav_1_2_and_ms_author_via` and `unknown_app_password_is_401_with_basic_and_bearer_challenges`
- [x] 21.2 Implement `PROPFIND` (Depth 0/1, live and dead properties, `stube:id`), refusing infinity; prove with `depth_1_lists_visible_children_with_rest_etags`, `depth_infinity_is_403_propfind_finite_depth` and `propfind_on_invisible_space_is_404`
- [x] 21.3 Implement `GET`/`HEAD` through the REST download path; prove with `dav_get_range_matches_rest_range` and `dav_on_disabled_module_is_404`

## 22. WebDAV write methods

- [x] 22.1 Implement `PUT` (streamed `Blobs::put`, create or replace, `If-Match`, `If-None-Match: *`) and `MKCOL`; prove with `put_creates_file_visible_over_rest`, `put_by_viewer_is_403`, `put_over_quota_is_507`, `mkcol_with_missing_parent_is_409` and `read_only_app_password_cannot_mkcol`
- [x] 22.2 Implement `DELETE` (to trash), `MOVE` and `COPY` with `Destination` and `Overwrite`; prove with `move_overwrite_f_onto_existing_is_412`, `move_overwrite_t_trashes_target`, `foreign_destination_is_502` and `copy_over_10000_nodes_is_refused_before_copying`
- [x] 22.3 Implement `PROPPATCH` with dead properties; prove with `proppatch_stores_dead_property_and_refuses_live`, `proppatch_over_64_properties_is_refused` and `repeated_put_with_idempotency_key_header_is_ignored`

## 23. WebDAV locks

- [x] 23.1 Implement `LOCK`/`UNLOCK`, lock-null creation, `lockdiscovery` and `If` evaluation; prove with `lock_put_with_token_unlock_succeeds`, `put_without_token_on_locked_file_is_423`, `lock_on_unmapped_url_creates_empty_file`, `viewer_cannot_lock`, `refresh_preserves_owner_and_returns_discovery_without_a_new_token`, `origin_form_refresh_accepts_the_configured_https_scheme`, `refresh_accepts_alternative_tags_and_independent_token_submission` and `lock_creation_and_release_respect_preconditions`
- [x] 23.2 Enforce locks for REST and shared Files write services and sweep expired locks; prove with `rest_rename_of_file_locked_by_other_account_is_files_locked`, `lock_owner_rest_write_passes` and `expired_lock_no_longer_blocks_writes`; prove collection writes, trash and sweep behavior with `rest_creation_in_a_locked_collection_requires_its_owner`, `rest_move_checks_both_parent_collection_locks`, `restored_collection_and_children_can_take_fresh_locks`, `pending_settlement_waits_for_the_file_lock_owner`, `concurrent_move_and_trash_observe_a_consistent_parent` and `sweep_removes_expired_locks_and_keeps_active_locks` (the current branch has no Files MCP write tools; future tools must use these guarded services)
- [x] 23.3 Add client interop tests from checked-in representative request fixtures (Finder, Windows Mini-Redirector, GNOME gvfs, rclone); prove with `finder_transcript_round_trip`, `windows_transcript_round_trip`, `gvfs_transcript_round_trip` and `rclone_transcript_round_trip`

## 24. External mounts: safe opener

- [x] 24.1 Implement `ExternalFs` on Linux with `openat2` (`RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS`, optional `RESOLVE_NO_XDEV`) and the component-wise fallback; prove with `symlink_component_is_not_followed`, `dotdot_component_is_rejected_before_syscall`, `symlink_swapped_in_after_scan_is_not_found` and `bind_mount_crossing_is_refused_with_one_filesystem`
- [x] 24.2 Verify `(dev, ino)` after open and queue targeted rescans on mismatch; prove with `replaced_inode_returns_not_found_and_queues_rescan` and `opener_never_opens_for_writing` (seccomp-free check: all open flags asserted read-only)
- [ ] 24.3 (everything but the content source is done, which waits for #2824) Implement external downloads, copies and streamed archive entries through the opener and extend the managed `files/file` content source to external files; allow folder copies containing external descendants only through the safe opener; prove with `external_download_supports_ranges`, `copy_external_into_home_creates_blob`, `copy_folder_with_external_descendant_uses_safe_opener`, `photos_style_job_reads_external_file_via_ctx_content`, `archive_reads_external_file_via_opener`, `archive_lists_external_open_failures`, and for denied access `whoever_cannot_see_a_mounted_file_reads_none_of_it`, `whoever_cannot_see_a_mounted_file_copies_none_of_it` and `a_queued_copy_reads_nothing_for_someone_who_lost_access`

## 25. External mounts: attach and administration

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)").

- [x] 25.1 Implement `GET /mounts/available`, `POST /mounts`, `GET /mounts`, `GET /mounts/{id}`; prove with `attach_creates_folder_and_mount` (the scan job is enqueued once jobs-and-events provides the module job service; until then the attachment reports `scanning`), `attach_of_mount_not_allowed_for_household_is_not_found`, `member_cannot_attach`, `second_attach_is_already_attached` and `responses_never_contain_host_path`
- [x] 25.2 Prove retries with `attach_retry_with_same_key_creates_one_attachment`
- [x] 25.3 Make external nodes read-only across REST, MCP and WebDAV through the shared node write paths; prove with `rename_external_file_is_read_only`, `trash_external_file_is_read_only` and `move_out_of_mount_is_read_only` (`dav_put_into_mount_is_403` moves to group 22.1: WebDAV routes do not exist yet; its handler will call these same guarded paths)

## 26. External mounts: scanning

Requires: files group 34 ("Core: writes from job and event scopes").

- [x] 26.1 Implement `files.mount-scan` (walk, skip symlinks, special files, other filesystems and non-UTF-8 names, batches of 500, resumable); prove with `scan_creates_rows_without_blobs_and_created_events`, `scan_skips_symlink_to_etc`, `scan_skips_fifo_and_device_nodes` and `scan_resumes_after_crash_without_duplicates`
- [x] 26.2 Detect changes and moves (`content_version`, inode-based moves); prove with `overwritten_file_emits_updated_content`, `renamed_on_host_emits_moved_with_same_id` and `removed_on_host_emits_trashed`
- [x] 26.3 Implement `POST /mounts/{id}/scan` and the periodic scheduler; prove with `member_cannot_rescan`, `rescan_retry_with_same_key_queues_one_job` and `scan_interval_elapsed_enqueues_scan` (amended: the route answers 202 `{job}` and takes no body yet — `accept_new_root` and `confirm_removals` arrive with 27.2 and 27.3; attaching also enqueues the first scan, the half 25.1 deferred until the module job service existed, proven by `attach_enqueues_one_scan_per_attachment`; `periodic_scan_schedule_is_contributed` pins the every-minute per-household schedule that calls `periodic` (27.1 moves it from five minutes); the scheduler only enqueues `ready` attachments, and a rescan of an `unavailable` or `removal_held` attachment is `409 files:mount-not-ready` (a D22 amendment) until 27.2/27.3 give it the recovery or removal-confirmation body)

## 27. External mounts: watching, loss and detach

- [x] 27.1 Implement the inotify watcher with debouncing, `ENOSPC` degradation and re-arming on `module.enabled`; prove with `new_file_appears_within_a_minute_with_inotify`, `watch_limit_falls_back_to_periodic_and_sets_metric` and `watcher_rearms_after_module_enabled` (amended: the watcher runs per attachment of the household that owns it — a module cannot enumerate other households — and only records each debounced directory; the household's `files.mount-periodic` tick, now every minute, enqueues the targeted scan, because a module cannot mint the household scope a job queue needs. It is armed by attach, by that tick and by the household's `module.enabled` delivery (tested through the handler with an installed module context), and stopped by `module.disabled`; `watcher_rearms_after_module_enabled` covers the arming helper and the subscriber registration directly. The e2e test runs on every platform the watcher supports, not only Linux, and asserts the file's `created` event; the delay is bounded by the two-second debounce plus the one-minute tick, so the spec separates the tick that queues the scan from the scan that writes the row; a burst of more than 32 directories falls back to one full scan rather than dropping a branch; access events (the scanner's own reads) are ignored; and one scan attempt per attachment at a time is enforced by a `scan_lease_until` column, so a second attempt retries with `files:scan-busy`. A root that is merely absent does not degrade the watcher, and a successful re-arm clears the degradation and its gauge.)
- [x] 27.2 Implement the root check, `unavailable` state, recovery and `accept_new_root`; prove with `unmounted_dataset_marks_unavailable_without_deletes`, `unavailable_download_is_503_with_retry_after`, `root_with_new_identity_waits_for_admin` and `returning_root_triggers_full_scan` (amended: group 24 has not landed, so the download test proves the availability check on the external download path — an unavailable mount answers 503 with `Retry-After: 300` — while an available external download still answers 404 until the opener exists. `POST /mounts/{id}/scan {accept_new_root: true}` records the current identity and starts a full scan; the recovery pass re-enables an unavailable attachment whose root returns with the identity it was attached with.)
- [x] 27.3 Implement the mass-removal guard and confirmation; prove with `removing_60_percent_holds_removals`, `confirm_with_wrong_count_is_removal_count_changed` and `member_cannot_confirm_removals` (amended: the guard applies to full scans, holds at more than 25 % and 100 rows, and `confirm_removals` moves the attachment to `ready` and enqueues a confirmed full scan whose payload carries the count, which skips the guard for that run.)
- [x] 27.4 Implement detach and configuration-change handling; prove with `detach_deletes_rows_with_events_and_keeps_host_dir`, `detach_retry_with_same_key_returns_same_job` and `household_removed_from_allow_list_becomes_unavailable` (amended: `DELETE /mounts/{id}` answers 202 and queues `files.mount-detach`, which deletes rows in batches of 500 with `deleted` events and tuples and then removes the mount with `mount.deleted`; removing a household from the allow list is the existing recovery pass, now tested.)

## 28. Web UI: bundle, views and live updates

Requires: jobs-and-events group 16 ("SSE stream basics").
Requires: client-architecture group 4 ("`@stube/sdk`: contract and helpers"), client-architecture group 17 ("Shell implementation of `ModuleContext`"), client-architecture group 7 ("`WebBundle` contribution and `stube-web-embed`"), client-architecture group 9 ("`stube-web`: bundle serving and validation"), client-architecture group 10 ("UI manifest endpoint").

- [x] 28.1 Scaffold the Files bundle (Svelte 5, Vite, TypeScript) implementing `mount(el, ctx)` in `server/crates/stube-files/web/`; prove with `mount.test.ts::two_windows_keep_independent_state`
- [x] 28.2 Build the sidebar of spaces, breadcrumbs, virtualised list and grid, details panel (metadata) and empty/loading/error states with design tokens; prove with component tests `list_renders_10000_rows_virtualised`, `error_state_shows_problem_title` and `dot_files_hidden_unless_show_hidden`
- [x] 28.3 Refresh from `StateChange` and `/changes`, and render unavailable mounts and held removals; prove with `remote_upload_appears_without_reload` and `unavailable_mount_shows_banner`
- [ ] 28.4 Embed the Files bundle in the crate, served under `/ui/modules/files/<hash>.js` (Requires files task 3.1); prove with `bundle_route_404_when_module_disabled`
- [x] 28.5 Add "Shared with me" (`/api/v1/shares` received by the caller, with the sharer's name), Trash per space (`/spaces/{id}/trash`) and Mounts for household admins to the sidebar, and recent activity to the details panel; load the place list only once both its data and module are ready, offer **Try again** after a failed place-list load, and focus the Trash list after navigating from a folder; prove with `shared_with_me_lists_sharer`, `trash_lists_original_path`, `offers_try_again_when_the_place_list_fails_to_load_and_recovers` and `focuses_the_trash_list_when_navigating_from_a_folder`
- [x] 28.6 Restore one trashed item from a visible control in Trash, checking `delete` on only the selected item before offering **Restore**, saying `You can’t restore this item.` when the answer is false, and offering **Try again** when that check fails, keeping an uncertain key through 408, 429 and generic 409 `urn:stube:problem:conflict`, explaining the returned name and real destination, returning focus to the list or its container on an empty trash, and ignoring answers after leaving; prove with `restores_a_selected_item_and_reports_the_returned_name_and_destination`, `hides_restore_without_delete_and_shows_server_refusals_with_a_fresh_key`, `offers_a_retry_when_the_delete_check_fails`, `blocks_duplicate_presses_reuses_keys_for_uncertain_answers_and_drops_gone_items` and `ignores_a_restore_answer_after_leaving_the_trash`; add the single-item Trash instructions to `docs/general-modules.md`
- [x] 28.7 Restore several selected trashed items from the visible action, checking `delete` only for selected rows with positive permission, explaining mixed and all-denied selections without dropping rows, showing each returned name and known destination for mixed or nonordinary batches while keeping the count only for ordinary batches and single-item wording, bounding restore and combined error toasts to 500 UTF-16 units while retaining all sentences that fit, prioritizing nonordinary results with Unicode-safe ellipsized names and destinations, summarizing ordinary items, counting omitted results and failures, omitting a final item rather than squeezing an ellipsis-only name when fewer than 120 UTF-16 units remain while keeping short full sentences that fit, and keeping failed rows selected to retry, showing **Try again** immediately for a terminal failed check beside a waiting sibling lookup while retrying only failed rows without stale overwrites, restoring selected folders in stable shallowest-visible-depth order before bounded files, counting optional `original_ancestor_ids` when present or visible original-path components without `…/` otherwise, using optional `original_ancestor_ids` (including an empty list or hidden subset) as the only dependency and skip identity when present, otherwise trusting a known direct parent ID at an exact failed path including a different live parent while strict-prefix path-guarding indirect descendants and the full path for missing IDs, skipping direct, unselected-intermediate and truncated-path indirect descendants when a selected parent fails including 404 rather than falling back to the root while independent rows continue, keeping keys through uncertain answers and parallel lookup pauses, and preserving the five 28.6 tests unchanged alongside additive tests; prove with `restores_selected_items_from_the_visible_action`, `reports_each_mixed_restored_name_and_known_location_in_a_batch`, `omits_a_prioritized_item_when_the_remaining_slot_is_too_small`, `bounds_a_long_mixed_restore_message_with_priority_and_omitted_count`, `bounds_a_single_long_unicode_rename_and_keeps_its_destination`, `bounds_combined_restore_errors_and_keeps_selection_to_retry`, `shows_try_again_for_a_failed_check_while_a_sibling_lookup_is_pending`, `reports_a_partial_batch_and_removes_an_item_that_is_gone`, `resets_trash_state_between_places`, `restores_at_most_four_items_at_once`, `restores_a_selected_parent_before_its_trashed_child`, `restores_parent_folder_before_child_folder_when_list_order_is_reversed`, `restores_parent_folder_before_indirect_descendant_folder_when_list_order_is_reversed`, `restores_direct_child_folder_of_successful_same_path_folder_when_its_twin_fails`, `ignores_exact_legacy_parent_path_when_the_parent_id_is_a_different_live_folder`, `restores_same_path_nested_indirect_descendant_using_ancestor_ids`, `skips_child_folder_when_reversed_ancestor_fails`, `skips_indirect_folder_with_unselected_intermediate_when_reversed_ancestor_is_gone`, `uses_only_ancestor_ids_for_hidden_subset_and_empty_list`, `keeps_path_guard_for_legacy_child_without_parent_id_when_parent_fails`, `orders_equal_visible_depth_folders_stably`, `skips_children_when_a_selected_parent_fails_and_continues_independent_rows`, `explains_mixed_and_all_denied_selections_without_dropping_rows`, `reports_plural_restore_errors`, `does_not_attribute_one_failure_reason_to_every_item_when_reasons_differ`, `groups_failures_by_reason_in_first_seen_order`, `keeps_permission_errors_retried_by_eachInParallel` and `skips_an_indirect_descendant_after_a_truncated_parent_path_failure`; update the Trash guide paragraph for several items and device selection limits
- [x] 28.8 Offer **Restore** in the trash item menu through the shared item-menu gesture handling for right click, keyboard and long press, checking only selected rows and intentional menu targets (none on hover or touch scroll), opening the menu immediately on the first request with disabled `Checking…` until a positive answer becomes **Restore**, a denied answer shows disabled singular/plural denial, a failed check offers **Try again** immediately even while a sibling lookup waits and retries only failed targets, a known no leaves the system menu, Escape/outside click/scroll closes without reopening on a slow answer, and long press preserves the whole selection; prove with `tests/browser/item-menu.test.ts` (`restores_a_trashed_item_from_its_menu`, `restores_the_selected_trash_items_from_the_keyboard_menu`, `long_press_on_a_selected_trash_item_keeps_the_selection_and_restores_it`, `opens_an_unselected_menu_target_immediately_and_waits_for_a_slow_answer`, `shows_a_disabled_singular_denial_after_a_slow_no`, `shows_a_disabled_plural_denial_after_a_slow_no`, `shows_a_disabled_mixed_denial_after_a_slow_no_like_the_toolbar`, `offers_try_again_in_the_menu_after_a_failed_check`, `offers_try_again_from_the_menu_while_a_sibling_lookup_is_pending`, `closes_the_menu_on_escape_before_a_slow_reply_and_keeps_keyboard_focus`, `does_no_permission_checks_on_hover_or_touch_scroll`, `leaves_the_trash_without_restore_when_delete_is_not_allowed`); update the Trash guide paragraph and item-menus task 3.2

## 29. Web UI: upload, drag and drop, keyboard

Requires: client-architecture group 4 ("`@stube/sdk`: contract and helpers"), client-architecture group 17 ("Shell implementation of `ModuleContext`"), client-architecture group 19 ("Window manager"), client-architecture group 20 ("Dock, launcher apps and account menu"), client-architecture group 25 ("Background surfaces and mini-player host"), client-architecture group 35 ("Notifications tray and Web Push").

- [x] 29.1 Implement drop, picker and paste of files and folders, folder creation and the resumable upload queue in module scope reporting through `ctx.progress`, never a background surface (3 parallel, BLAKE3 in a worker, pause, resume, retry, cancel); prove with `dropped_folder_tree_is_recreated`, `interrupted_upload_resumes_from_server_offset`, `queue_survives_window_close` and `quota_error_pauses_queue`
- [x] 29.2 Implement drag between windows with `application/x-stube-object`; prove with `drag_between_windows_moves_files` and `ctrl_drop_of_files_id_from_other_module_copies`
- [x] 29.3 Implement the keyboard model and accessible names; prove with `f2_renames_and_keeps_focus`, `type_ahead_focuses_match`, `f6_cycles_regions` and an axe accessibility check without violations
- [x] 29.4 Implement the clipboard keys (Ctrl or Cmd+C, X and V between windows); prove with `cut_and_paste_moves_between_folders`
- [x] 29.5 Implement a visible "Move to…" action with a destination browser for windows that cannot drag; prove with `move_to_shows_a_denied_space`, `move_to_uses_the_last_space_chosen`, `move_to_keeps_destination_during_request`, `move_to_moves_selection_into_chosen_folder`, `move_to_refuses_invalid_destinations`, `move_to_retry_sends_the_same_keys_for_unmoved_items`, `move_to_denied_keeps_item_selected_and_in_place` and `move_to_drops_items_that_left_the_folder`
- [x] 29.6 Implement Space to toggle the preview of the selected file, over the mounted folder so closing keeps its folder, selection, scroll and focus (split from 29.4); prove with `space_toggles_preview`, `space_keeps_selecting_unselected_items_and_with_modifiers`, `space_in_the_preview_leaves_controls_to_themselves`, `space_on_media_controls_does_not_close_the_preview`, `denied_preview_shows_the_problem_and_space_still_closes` and, in the real bundle in Chromium, `files-preview.test.ts`

## 30. Web UI: open-with, sharing, link mode, phone layout

Requires: client-architecture group 4 ("`@stube/sdk`: contract and helpers"), client-architecture group 17 ("Shell implementation of `ModuleContext`"), client-architecture group 26 ("Compact mode").
Requires: client-architecture group 38 ("Public share page")

- [x] 30.1 Implement open-object dispatch, the "Open with" menu and the built-in viewer (text, PDF, image, audio, video, download otherwise); prove with `opening_audio_delegates_to_music`, `unknown_type_offers_download_only`
- [x] 30.2 Implement the sharing panel through `/api/v1/shares` and `/api/v1/share-links`; prove with `create_link_shows_url_once` and `share_actions_hidden_without_share_permission`
- [x] 30.3 Implement link mode and the phone layout; prove with `link_mode_is_read_only_rooted_at_link` and `phone_back_returns_to_parent_with_scroll_position`
- [x] 30.4 Implement phone selection by long press and an action sheet for the selection; prove with `long_press_selects_and_opens_action_sheet`
- [x] 30.5 List only authorized modules with built web bundles in "Open with"; prove with `hides_unbuilt_and_unauthorized_openers_but_keeps_files_preview`, `explicit_audio_preview_uses_the_files_content_route` and `falls_back_to_files_when_music_advertises_without_a_bundle`

## 39. Web UI: save shared files

Requires: files group 29 ("Web UI: upload, drag and drop, keyboard"), files group 30 ("Web UI: open-with, sharing, link mode, phone layout").

- [x] 39.1 Extract the folder browser of `MoveDialog` into `FolderPicker` with no change in behaviour; prove with the existing `move-to.test.ts` cases passing unchanged (they cover a destination without `edit`, spaces and a failed listing)
- [x] 39.2 Give each upload item one `Idempotency-Key` for its create, kept across retries after a lost answer and renewed after a definitive one, and let `UploadQueue.add` answer the ids it queued; prove with `lost_create_answer_is_retried_with_the_same_key` and `refused_create_is_retried_with_a_fresh_key`
- [x] 39.3 Implement `/save` (D28): list the shared files, pick a folder with `FolderPicker`, check the folder and `edit` again before queuing, and save through the upload queue, with cancel, read-only and external folders, lost access, same names, double activation and an empty share handled; prove with `save_shared_pdf_creates_it_in_the_chosen_folder` (including an axe check without violations), `cancel_sends_nothing`, `cancel_during_folder_check_starts_no_upload`, `viewer_and_external_folders_cannot_be_saved_to`, `access_lost_after_choosing_uploads_nothing`, `deleted_folder_uploads_nothing`, `same_name_is_renamed_not_replaced`, `second_save_activation_is_ignored` and `no_share_intent_offers_open_files`; add "Save shared files" to `docs/general-modules.md`
- [x] 39.4 Recover from refused files: a failed file shows its reason, "Try again" and, for all failed files, "Choose another folder" that sends only them to the next folder; prove with `refused_file_offers_try_again_and_another_folder` and `try_again_after_lost_create_makes_one_file`; extend the guide
- [ ] 39.5 Let `UploadQueue.add` take a claimed file (`ClaimRequest`, D28 "Claimed files"): create it from its blob with the item's idempotency key and no bytes, fail an ended claim (clock or 404) for good without a retry; prove with `claim_is_created_from_its_blob_without_sending_bytes`, `lost_claim_create_answer_is_retried_with_the_same_key`, `refused_claim_create_can_be_retried_with_a_fresh_key`, `expired_claim_sends_nothing_and_cannot_be_retried` and `claim_the_server_no_longer_knows_ends_without_a_retry`
- [ ] 39.6 Read `ctx.intent.uploads` in `/save` (D28 "Input", "Claims"): validate and list claims with the files, leave out ended ones with a share-again line, save the rest through `ClaimRequest` with the existing folder checks, retry and rename rules, and show a share-again row with no retry for a claim that ends later; prove with `shared_claim_is_saved_without_a_second_upload` (including an axe check without violations), `claim_cannot_be_saved_into_a_folder_the_person_may_not_edit`, `refused_claim_is_retried_in_another_folder_and_files_and_claims_mix`, `double_activation_creates_each_claim_once`, `lost_claim_create_answer_makes_one_file`, `expired_claims_are_left_out_and_say_to_share_again`, `only_expired_claims_offer_nothing_to_save`, `claim_that_ends_while_choosing_is_not_retried`, `another_folder_takes_only_the_claims_that_can_still_be_saved`, `claim_the_server_does_not_know_says_to_share_again` and `unreadable_claims_are_skipped_and_said`; extend "Save shared files" in `docs/general-modules.md`
- [x] 39.7 Declare the bundle contract `^1.3` in the Files manifest and type claims with the SDK's `UploadClaim` instead of a local structural type; prove with `files_bundle_declares_the_contract_that_reads_claims` (the built `stube-bundle.json`) and by keeping the real-bundle host tests green on a 1.3.0 host
- [x] 39.8 Run the real built Files bundle on `host.js` in Chromium with a modelled app handoff (`uploads.take` after `session.verify`, once); prove with `claimed_pdf_is_saved_to_the_chosen_folder_with_no_bytes_uploaded`, `a_claim_that_ended_is_left_out_and_the_others_are_saved`, `only_ended_claims_leave_nothing_to_save_and_send_nothing`, `a_claim_the_server_does_not_know_says_to_share_again_without_a_retry`, `a_denied_handoff_fails_the_mount_before_the_bundle_runs`, `a_stale_handoff_fails_the_mount_before_the_bundle_runs`, `a_reloaded_page_is_not_handed_the_claims_again` and `a_host_that_speaks_an_older_contract_is_told_to_update_and_runs_nothing` (`clients/packages/stube_module/web/e2e/files-save-claims.test.ts`)

## 40. Web UI: copy a signed-in link

Requires: files group 30 ("Web UI: open-with, sharing, link mode, phone layout"), mobile-apps group 26 ("General app: links and share intents (scope `ui`)", whose slice 26.1a accepts the shape).

- [x] 40.1 Add "Copy link" to the details panel (spec `files-web-ui` "Copy a signed-in link"): build `<origin>/app/files/{folder|file}/<global id>` from `ctx.basePath` and `fillRoute`, write it on the member's own activation only, show a read-only selectable field when the write is refused, and drop it when the selection changes; prove with `copy_link_writes_the_canonical_folder_link`, `copy_link_writes_the_canonical_file_link`, `link_has_no_query_fragment_or_credentials`, `nothing_is_written_read_or_created_without_the_click`, `refused_write_shows_a_selectable_link`, `refused_link_does_not_follow_the_selection`, `late_answer_for_another_item_is_ignored`, `public_link_window_offers_no_signed_in_link` and axe checks without violations, in `copy-link.test.ts`
- [x] 40.2 Prove it in the real Files bundle in the headless host page, wide and compact; prove with `files-link.test.ts` (`details_copy_link_writes_the_canonical_link`, `phone_actions_details_copy_link`, `refused_clipboard_shows_the_link_to_select`), with the copied shape checked against Hub's accepted pattern in `link_has_no_query_fragment_or_credentials`; add "Copy a link to a folder or file" to `docs/general-modules.md`

## 31. OpenAPI and Dart client

Requires: api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)").

- [ ] 31.1 Document every REST route with `utoipa` operations and components; prove with the gateway's route/document parity check and `make api-check` failing before regeneration
- [ ] 31.2 Regenerate `server/openapi.json` and the Dart `stube_api` client, and update `stube_core` call sites if any; prove with `make api-check` passing
- [ ] 31.3 Update `.claude/skills/stube-module/SKILL.md` with the Files module as the reference example (WebDAV via `stube-dav`, external content via `ContentSource`); prove with `make spec-check` passing

## 32. Integration and verification

- [x] 32.1a Prove a private Home copy can be shared with one editor and revoked without exposing it to a third member or changing the source with `private_folder_editor_loses_access_on_revocation` (#1602)
- [ ] 32.1 Add an end-to-end test: upload, share, link download, WebDAV read, trash, restore, export; prove with `files_end_to_end_family_flow`
- [ ] 32.2 Run `make check` and fix every finding
- [ ] 32.3 Run the project `verify` skill against a throwaway server with Files enabled and one external mount, and record the result in the PR

## 33. Core: content reads declaration and `read_for`

Requires: files group 2 ("Core: object content service"), authorization group 4 ("Check evaluation").

- [x] 33.1 Add `Manifest.content_reads` (const builder, default empty, WIT `content-reads`) and refuse reads of undeclared types in the `Content` service; prove with `read_of_undeclared_type_is_forbidden`, `subscriber_without_declaration_is_forbidden` and `own_type_needs_no_declaration`
- [x] 33.2 Add `content_reads` to the items of `GET /api/v1/household/modules`; prove with `household_modules_item_lists_content_reads`. The tool `core_list_modules` is not there yet; it will answer the same items.
- [ ] 33.3 Add `Content::read_for(scope, object, via, range)` (principal scopes only, `view` on `via`, direct tuple from `via` to `object`, logged and counted); prove with `album_viewer_reads_source_through_asset`, `read_for_without_relation_is_not_found`, `read_for_without_view_on_via_is_not_found`, `read_for_from_job_scope_is_forbidden` and `read_for_via_of_other_module_is_forbidden`
- [ ] 33.4 Specify `meta.etag` for Files' source (content version plus hash prefix for managed files, hashed stat tuple for external ones); prove with `rename_keeps_content_etag` and `replace_changes_content_etag`

## 34. Core: writes from job and event scopes

Requires: authorization group 3 ("Tuple store, RLS and writes"), blob-storage group 5 ("Reference, release and charges"), jobs-and-events group 1 ("Contracts in stube-sdk").

- [x] 34.1 Bind `ctx.authz()` to the calling module and add `Authz::write_scoped` and `remove_object_scoped` (job or event actor of the transaction's household, object types of the calling module only, `actor_type = 'system'`, client `module:<id>`); prove with `scan_job_writes_parent_tuple_audited_as_system`, `scoped_write_on_foreign_type_is_forbidden`, `scoped_write_with_request_scope_is_forbidden`, `scoped_write_of_other_household_scope_is_refused` and `scoped_remove_object_revokes_links_and_bumps_epoch`
- [x] 34.2 Add `Blobs::reference_scoped` accepting only a `PutReceipt` from the same module and household, charged to the household; prove with `job_put_then_reference_scoped_charges_household`, `reference_scoped_with_foreign_receipt_is_not_found` and `retried_job_reference_is_idempotent`
- [x] 34.3 Add the WIT mapping (`blobs.reference-scoped`, host-side dispatch of guest `authz.write` from job scopes) and update `.claude/skills/stube-module/SKILL.md` (scoped writes from jobs and subscribers); prove with `wit_documents_contain_reference_scoped` and `make spec-check` passing

## 35. Core: instance-admin routes and module instance settings

Requires: api-gateway group 3 ("stube-gateway: route table and mounts (scope `server`)"), api-gateway group 6 ("stube-gateway: authentication and scopes (scope `server`)"), core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)").

- [x] 35.1 Add `RouteSpec.instance_admin` and mount such routes under `/api/v1/admin/<module>/` (`instance:admin`, step-up for unsafe methods, no household binding, `GET`/`PUT`/`DELETE` only, `Idempotency-Key` ignored, OpenAPI tag `admin`); prove with `instance_admin_route_serves_token_without_household`, `household_owner_on_instance_admin_route_is_forbidden`, `stale_auth_put_is_step_up_required` and `post_instance_admin_route_fails_startup`
- [x] 35.2 Add `core.module_instance_settings` (instance scope only), the `InstanceSettingsSchema` contribution and `ctx.instance_settings()` (`get` own document cached 5 s, `put` only for `instance:admin`, schema-validated); prove with `module_reads_only_its_own_instance_settings`, `put_without_instance_admin_is_forbidden`, `invalid_instance_settings_is_validation_with_pointer` and `setting_change_visible_within_five_seconds`
- [x] 35.3 Update `.claude/skills/stube-core-extension/SKILL.md` and `.claude/skills/stube-module/SKILL.md` with instance-admin routes and instance settings; prove with `make spec-check` passing

## 36. Instance-admin mount API

Requires: files group 35 ("Core: instance-admin routes and module instance settings"), files group 25 ("External mounts: attach and administration").

- [x] 36.1 Narrow the mount id rule to `^[a-z0-9][a-z0-9-]{0,23}$` and make `households` optional (default none); prove with `mount_id_longer_than_24_fails_validation` and `mount_without_households_is_allowed_for_nobody`
- [x] 36.2 Implement `GET /api/v1/admin/files/mounts` and `PUT /api/v1/admin/files/mounts/{id}/households` with the `InstanceSettingsSchema`; prove with `instance_admin_lists_mounts_with_effective_households`, `put_households_lets_household_attach`, `household_admin_on_instance_mount_route_is_forbidden`, `put_households_for_unknown_mount_is_not_found` and `repeated_put_keeps_same_list`
- [x] 36.3 Make `files.mount-recover` re-read effective households and mark removed households' attachments `unavailable`; prove with `household_removed_by_admin_becomes_unavailable_within_five_minutes`

## 37. Notifications

Requires: files group 16 ("Resolver, client surface, settings and member departure"), files group 27 ("External mounts: watching, loss and detach").
Requires: notifications-and-outbound group 16 ("`stube-notify`: kinds, preferences resolution and `Notify::send`")

- [ ] 37.1 Declare the `notify` capability and contribute `files.mount-unavailable` (category `storage`); prove with `files_contributes_mount_unavailable_kind`
- [ ] 37.2 Send `files.mount-unavailable` to owners and admins when an attachment becomes `unavailable` or `removal_held`; prove with `unavailable_mount_notifies_owners_and_admins_once` and `members_get_no_mount_notification`

## 38. Reconciliation: events, listings, conflicts and links

Requires: files group 12 ("Events and snapshot source"), files group 7 ("Listing, stat and folder creation REST"), files group 8 ("Create and replace files from uploads").

- [x] 38.1 Publish folder and file event data with `old_path` and `old_parent` on moves and renames; prove with `folder_move_event_carries_old_path_and_old_parent`, `folder_rename_event_carries_old_path` and `ancestor_move_publishes_no_file_events` and `subtree_sync_says_nothing_about_a_file_deleted_meanwhile`, and, with Photos and Music on a real server, `files_folder_moves::photos_follows_folders`, `music_follows_folders`, `a_renamed_folder_keeps_sidecars_and_shares`, `photos_passes_over_an_old_event` and `music_passes_over_an_old_event`
- [x] 38.1b Publish the current place of live files below changed folders once per household (`files.place-recovery.v1`, D10), so that paths stored before 38.1 become right; prove with `place_recovery_names_the_path_of_live_files_below_changed_folders`, `place_recovery_waits_for_the_change_before_it`, `place_recovery_waits_for_an_older_transaction_that_has_changed_nothing_yet`, `place_recovery_blocks_no_later_change`, `place_recovery_asks_for_the_page_again_while_an_older_transaction_is_open` and, with Photos and Music, `files_folder_moves::photos_passes_over_an_old_event` and `music_passes_over_an_old_event`
- [ ] 38.2 Add `blake3` to file items in listings, stat and batch stat; prove with `listing_items_carry_blake3_for_managed_files` and `external_items_have_null_blake3`
- [ ] 38.3 Add `on_conflict: "skip_if_same"`; prove with `skip_if_same_returns_existing_identical_file`, `skip_if_same_with_other_hash_is_name_conflict`, `skip_if_same_by_viewer_is_forbidden` and `skip_if_same_retry_returns_stored_200`
- [x] 38.4a Use the global ID in file and folder resolver routes so Hub can open copied links. Prove with `resolve_pdf_returns_title_mime_and_deep_link`, `resolve_folder_matches_copied_link` and `resolve_trashed_node_is_not_found`.
- [ ] 38.4b Set resolver `web_url` to `<public_url>/app<deep_link>`; prove with `web_url_uses_app_path`
- [ ] 38.5 Regenerate `server/openapi.json` and the Dart client for the new fields and routes, then run `make check` and the `verify` skill; prove with `make api-check` passing

## 41. Keep a visible space current without a shell event stream

Requires: files group 28 ("Web UI: bundle, views and live updates").

- [x] 41.1 Check for authorized changes while the Files tab is visible and catch up on return. Prove with `shared_upload_without_a_shell_event`, `hidden_or_closed_window_stops_polling` and `revoked_space_rechecks_folder_access`. Check with two members in the embedded shell that a shared upload appears and a private upload stays private.
- [x] 41.2 Keep following the folder after a temporary listing failure. Prove with `temporary_listing_failure_recovers_in_place`.
- [x] 41.3 Replace a listing when the session ended or the server was restored. Prove with `ended_session_replaces_listing_with_sign_in_problem` and `ended_session_keeps_local_note`.

Pilot check for #1604 (synthetic data, embedded shell in Chromium). With the Family space open, an invited editor uploaded over WebDAV. Before the fix the server listed the upload but the window stayed empty for 18 seconds. With the fallback the upload appeared and a private home file stayed absent (direct read returned 404). After a scheduled backup, a later upload appeared. Replacing the database and data volume from that backup caused the same page to receive 410, drop the later upload and show the next upload. The browser kept its pre-backup session at the same origin. This does not test expired sessions, sessions created after backup or a changed origin.

## 42. Save large files over WebDAV

Requires: files group 22 ("WebDAV write methods").

- [x] 42.1 Let a `PUT` carry up to `blobs.max_upload_size` without the request time limit, keeping the XML cap and the time limit for other methods. Prove with `a_put_larger_than_the_default_body_limit_is_stored`, `a_put_over_the_upload_limit_is_413_and_stores_nothing`, `an_oversized_xml_body_is_413` and `a_put_that_is_cut_off_leaves_the_old_file`.
- [x] 42.2 End a `PUT` that receives no byte for 60 seconds or outlives `blobs.upload_expiry` with 408, releasing its staged file and reservation. Module contract 1.18 adds `Blobs::upload_expiry`. Prove with `a_put_that_stalls_ends_frees_its_reservation_and_keeps_the_old_file`, `a_silent_body_ends_after_the_idle_limit`, `a_slow_but_steady_body_outlasts_the_request_time_limit` and `a_body_that_never_stops_ends_at_the_total_limit`.

## 43. Free space over WebDAV

- [x] 43.1 Answer `quota-available-bytes` and `quota-used-bytes` for collections from `Blobs::space` (module contract 1.19); prove with `stube-files` `tests/dav.rs::collections_answer_the_quota_properties_when_asked` and `stube-blobs` `tests/storage.rs::a_member_is_told_nothing_that_depends_on_what_others_hold` and `only_a_manager_is_told_the_free_disk_to_the_byte`, and `tests/dav.rs::an_external_mount_answers_no_quota_properties`, `a_failing_space_lookup_leaves_the_listing`, `space_is_looked_up_only_for_a_listed_managed_collection` and `a_stored_property_cannot_stand_in_for_a_quota_figure`

## 44. Download a folder without holding it in the page

Requires: files group 30 ("Web UI: open-with, sharing, link mode, phone layout").

- [x] 44.1 Hand a folder's ZIP to the browser's own download after asking the route whether it would be refused, and keep the in-page read for link windows; prove with `folder_zip_goes_to_the_browsers_own_download`, `refused_folder_zip_%s_is_said_in_the_page_and_starts_nothing` and the `link-mode.test.ts` case that downloads from a link

## 45. Whether an object still exists

Photos needs it to catch up after it was off (photos SA-12); Music keeps rows of its own for files in the same way.

- [x] 45.1 Add `Content::presence` and `ContentSource::presence` (D15, module contract 1.45) and answer them for `files/file` from the rows; prove with `stube-blobs` `tests/content.rs::presence_answers_the_job_of_a_subscribing_module_only`, `presence_is_unknown_while_the_owner_is_off_or_the_type_has_no_source`, `presence_passes_an_error_of_the_source_on` and `stube-files` `tests/mount_loss.rs::only_a_file_without_a_row_is_gone`.
- [x] 45.2 Share the steps of catching up as `stube_sdk::catch_up` (module contract 1.46) for Photos and Music; prove with the unchanged outcomes of `stube-photos` `catch_up::tests`.

## 46. Mounted files in Photos and Music

Requires: files group 24 ("External mounts: safe opener").

Design D29, issue #2824.

- [x] 46.1 Tell a content source who reads (D15, module contract 1.48); prove with `stube-blobs` `tests/content.rs::a_source_learns_who_reads`
- [x] 46.2 Serve mounted files through `files/file` to accounts, and refuse links, jobs and a reader that is not known (D29); prove with `stube-files` `tests/external.rs::other_modules_read_a_mounted_file_for_a_person_and_never_for_a_link` and `a_shared_album_opens_a_mounted_original_until_it_is_taken_back`
- [x] 46.3 Serve background readers with one turn per disk, and add the switch per mount to REST and MCP; merge it together with 46.4, which shows it on the Mounts page, so that the page never offers what Music cannot do. The label and the help name only Music. Photos skips mounted files in its jobs. Prove with `photos_style_job_reads_external_file_via_ctx_content`, `a_person_reads_while_a_job_holds_its_turn`, `a_mount_switched_off_opens_no_further_file`, `photos_leaves_no_failed_job_and_no_mark_for_a_mounted_file`, and denied tests for a member without `manage` and for an admin of another household
- [x] 46.4 Read mounted songs in Music from the list in its rows, in bounded runs behind uploads, with progress for admins and the switch on the Mounts page. Prove with `an_uploaded_song_is_indexed_while_mounted_songs_wait`, `a_disk_that_was_away_leaves_no_song_failed`, `songs_that_failed_before_are_read`, `a_run_ends_after_its_share_and_queues_itself`, `a_detached_folder_leaves_no_song` and `a_member_whose_access_ended_sees_no_mounted_song`; measure time, bytes read and scratch space on a synthetic folder
- [x] 46.5 Read mounted photos in Photos in the same way, end its skipping, and stop before the disk is full (D29). Prove with `stube-photos` `mounted::tests::a_disk_that_was_away_leaves_no_photo_failed`, `a_nearly_full_disk_makes_the_reading_wait`, `a_storage_that_refuses_previews_ends_the_run`, `a_run_ends_after_its_share_and_queues_itself`, `a_photo_that_is_never_what_the_scan_saw_fails_at_last`, `a_mounted_photo_wakes_the_run_and_gets_no_job_of_its_own`, `reading::tests::a_mounted_photo_waits_behind_fresh_uploads`, `stube-blobs` `tests/storage.rs::a_job_is_told_what_it_may_take_without_the_room_for_uploads`, and through the whole server with `stube` `tests/photos_mounted.rs`: `photos_in_a_folder_attached_long_ago_are_read`, `the_reading_leaves_the_files_as_they_are`, `a_detached_folder_leaves_no_photo_and_no_preview`, `a_member_whose_access_ended_sees_no_mounted_photo` and `a_link_to_the_folder_opens_no_photo_and_no_preview`; measure one file at a time
- [x] 46.6 Keep what a scan misses for 30 days, so that favourites, album places and playlists survive (D14, Files migration 26); prove with `stube-files` `tests/missing.rs` and `stube` `tests/mounted_files_away.rs::what_people_made_survives_a_missed_scan_and_ends_after_thirty_days`
- [x] 46.7 Name Photos on the switch, and show the admins how many mounted photos are done and why the reading waits, in `mounted` of `GET /status` and `photos_status` and as a line in Photos; merge it together with 46.5, so that no preview comes before the switch says so. Prove with `stube` `tests/photos_mounted.rs::a_switch_turned_off_for_music_stays_off_for_photos`, `mounted::tests::a_nearly_full_disk_makes_the_reading_wait` and `mounted.test.ts`
- [x] 46.8 Read mounted films in the same way, after the photos. Prove with `stube-photos` `mounted::tests::a_film_waits_for_scratch_space`, `films_are_read_after_the_photos` and `derive_worker_makes_the_previews_of_a_mounted_film`

## 47. Search with lost content

A person whose disk lost one file still finds all others by their text, and the lost one by its name (D16).

- [x] 47.1 Index a file whose content is lost without its text, and try again while storage is away; prove with `stube` `tests/files_lost_content.rs`
