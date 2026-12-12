# Tasks

Each group is one PR (< ~500 changed lines), commit scope `photos` unless noted. Test names are the failing tests to write first; integration tests use the Postgres harness from `stube-db` and the fake Files module from `stube-testkit` (task 1.3), which publishes `dev.stube.files.*` events, contributes the `dev.stube.files.file` `SnapshotSource`, the `files/file` authz type and a content provider. `Requires:` lines cite core and MVP changes (checked by `make spec-check`). `TODO-REQUIRES:` lines name groups other writers are adding after the reconciliation (`docs/mvp-reconciliation.md`) that are not on origin yet; they become `Requires:` lines once those groups exist.

## 1. Crate scaffold, manifest and configuration

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"), core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)"), files group 1 ("SDK: object content contract"), music group 1 ("Scratch contract in stube-sdk").

- [x] 1.1 Create `server/crates/stube-photos` (`kind = "module"`, depends on `stube-sdk` only) with the D1 manifest (capabilities incl. `scratch`, no `notify`, and the manifest field `content_reads: ["files/file"]`) and Cargo feature `photos` in `stube`; prove with `manifest::tests::declares_expected_capabilities`, `registry_accepts_photos_module`, and the architecture check passing. Amended: capabilities are declared by the group that first uses them, as in files; `search`, `activity` and `jobs` join the manifest in groups 16, 17 and 5 when their providers land, because startup refuses a declared capability no compiled-in component provides.
- [x] 1.2 Add `config.rs` for `[modules.photos]` (D19 keys, defaults, ranges) and `validate_config` checking tool paths; prove with `config::tests::defaults_apply`, `decode_memory_out_of_range_is_rejected`, `missing_ffmpeg_fails_naming_key`, `unknown_key_fails_startup`. Amended: `validate_config` refuses a tool path that is set but missing or not executable; a tool that is neither set nor on `PATH` warns from `start` instead of aborting, so a server without `ffmpeg` still starts until group 7's decode jobs need it.
- [x] 1.3 Add the fake Files module to `server/crates/stube-testkit` (events with Files' data shape, snapshot source, `files/file` type with `view`/`edit`/`share`, in-memory content source with an "offline" switch) and a fake `PhotoIntelligence` for this change's tests; prove with `testkit::fake_files::tests::emits_created_with_version`. Amended: the fake `PhotoIntelligence` moves to 14.1, which defines the trait it implements.

## 2. Asset schema and authorization types

Requires: core-foundation group 8 ("`stube-db`: tenancy and transactions"), authorization group 2 ("Schema compiler, built-ins and configuration"), files group 6 ("Authorization types and spaces").

- [x] 2.1 Add migration `0001_photos.sql` (assets, overrides, account state, derivatives, sidecar tables; D18) using only the core helpers; prove with `migrations::tests::photos_tables_enforce_tenant_rls`, `asset_unique_per_file`, and the core-foundation startup invariant check passing.
- [x] 2.2 Contribute the `photos/asset` and `photos/album` `AuthzTypeDef`s (D7; no `photos/person`, no `owner` tuple on assets); prove with `authz::tests::library_follows_file_view`, `album_viewer_sees_items`, `admin_cannot_view_private_album`, `link_viewer_sees_only_album_items`, `asset_link_viewer_sees_only_that_asset`, `asset_share_follows_file_share`, `no_person_type_contributed`. Amended: `photos/asset#viewer` accepts `S::SHAREES_AND_LINK` rather than only `core/link`, because authorization refuses a share role that does not accept every sharee; the only share Photos creates on an asset is still a single-asset link.

## 3. stube-xmp helper crate (scope `photos`)

- [x] 3.1 Create `server/crates/stube-xmp` (`kind = "helper"`) parsing XMP packets and sidecars (dc, exif, xmp, photoshop, MWG regions) with size and depth limits; prove with `parse::tests::reads_lightroom_sidecar`, `reads_darktable_sidecar`, `reads_mwg_face_regions`, `truncates_packet_over_limit`, `rejects_entity_expansion`.
- [x] 3.2 Add the writer producing the D5 sidecar; prove with `write::tests::round_trips_description_date_gps_rating_regions`, `output_is_valid_rdf_xml`, `escapes_user_text`.

## 4. Metadata parsers and capture-time precedence

- [x] 4.1 Implement `meta::exif` and `meta::video` on `nom-exif` (JPEG, HEIF/AVIF, PNG, TIFF/RAW, ISO BMFF, Matroska) with the 4 MiB header limit; prove with fixture tests `exif::tests::iphone_heic`, `pixel_jpeg_with_offset`, `nikon_nef`, `video::tests::iphone_mov_location_and_creationdate`, `mp4_moov_at_end_needs_ranged_read`.
- [x] 4.2 Implement `meta::time` (D4 candidates, GPS-derived offset, filename patterns) and field precedence; prove with `time::tests::offset_from_exif`, `offset_from_gps_time`, `filename_pattern_pixel`, `mtime_fallback`, `precedence::tests::sidecar_beats_embedded`, `override_beats_all`, `camera_junk_description_ignored`.

## 5. Ingestion subscriber and asset lifecycle

Requires: jobs-and-events group 11 ("Event outbox"), jobs-and-events group 13 ("Router and delivery lanes"), jobs-and-events group 21 ("Snapshot backfill"), blob-storage group 5 ("Reference, release and charges"), files group 12 ("Events and snapshot source").
Requires: files group 34 ("Core: writes from job and event scopes")

- [x] 5.1 Add subscriber `photos.files` (`backfill: true`) creating and updating asset rows (`content_blake3` from `data.blake3`), `source` tuples written in the event scope, and `asset.created` events; prove with `ingest::tests::created_event_makes_pending_asset`, `snapshot_backfill_indexes_existing_files`, `stube::photos_backfill::startup_backfill_exposes_existing_managed_file_in_photos_timeline`, `redelivery_is_idempotent`, `non_media_ignored`, `external_file_indexed`, `disabled_module_creates_nothing`, `no_owner_tuple_written`. Spec amendment: extraction enqueueing begins with group 6, which contributes `photos.extract`.
- [x] 5.2 Handle `updated`, `moved`, `trashed`, `restored`, `deleted` and folder events (D3), including `remove_object`, blob release and `asset.deleted`; prove with `lifecycle::tests::new_version_keeps_overrides`, `move_updates_path_without_extract`, `trashed_hidden_everywhere`, `restore_keeps_albums`, `delete_releases_blobs_and_tuples`, `delete_calls_hook_asset_deleted`, `folder_move_uses_old_path_and_path`, `folder_rename_rewrites_path`, `file_rename_updates_path_without_extract`.

## 6. Extraction job, sidecar pairing and Live Photos

Requires: jobs-and-events group 3 ("Enqueue, dedup and fairness"), files group 2 ("Core: object content service").

- [x] 6.1 Implement `photos.extract` reading headers with `ctx.content().read` in the job scope, applying D4, pairing sidecar files by the ownership order of D3 (videos never own, full file name first, deterministic short-name ties, losing and gaining assets extracted again, no extraction for an unchanged owner and version), and parsing named MWG regions for the intelligence hook added in 14.1. Add independent snapshot recovery subscribers for existing pending assets (`photos.extract.recovery.v2`) and for existing sidecar pairings (`photos.sidecar.pairing.recovery.v1`, with migration 3 `sidecar_files.pairing_revision`) after upgrade; prove with `server::tests::startup_recovery_extracts_existing_pending_photo_and_video_without_reupload`, `server::tests::startup_recovery_moves_a_video_held_xmp_to_the_photo_without_reupload`, `extract::tests::sets_metadata_and_enqueues_derive`, `extract::tests::legacy_video_sidecar_association_does_not_import_xmp`, `extract::tests::extraction_prefers_full_filename_sidecar_over_lower_id_short_name`, `ingest::tests::late_sidecar_reextracts_image`, `ingest::tests::late_short_name_sidecar_reextracts_image`, `ingest::tests::content_update_requeues_extraction_for_new_version`, `ingest::tests::sidecar_pairs_when_image_is_already_indexed`, `ingest::tests::sidecar_pairs_when_image_arrives_later`, `ingest::tests::sidecar_does_not_pair_across_image_extensions`, `ingest::tests::full_filename_sidecar_prefers_jpeg_over_same_stem_png_in_any_arrival_order`, `ingest::tests::displaced_png_reextracts_without_the_sidecar_metadata`, `ingest::tests::video_sidecar_stays_unpaired_in_any_arrival_order`, `ingest::tests::short_name_ties_pick_one_owner_in_every_arrival_order`, `ingest::tests::replayed_files_events_cause_no_second_extraction`, `ingest::tests::a_new_owner_displaces_the_old_one_and_both_are_extracted_again`, `ingest::tests::a_known_sidecar_upsert_extracts_only_its_owner_again`, `ingest::tests::recovery_moves_a_video_held_sidecar_to_the_photo_and_is_idempotent`, `ingest::tests::recovery_corrects_a_png_holding_full_and_short_name_sidecars`, `ingest::tests::recovery_never_crosses_households`, `ingest::tests::recovery_does_nothing_for_a_household_without_photos`, `ingest::tests::pairing_recovery_has_its_own_snapshot_backfill_lane`, `migrations::tests::photos_tables_enforce_tenant_rls`, `offline_mount_retries`, `changed_etag_restarts`, `oversized_xmp_truncated_not_failed`, `extract::tests::mwg_regions_are_parsed_for_hook`, `extract::tests::embedded_only_resolution_keeps_named_faces`, `meta::precedence::tests::sidecar_named_faces_win_over_embedded`, `meta::precedence::tests::embedded_named_faces_used_without_sidecar_faces`, `meta::precedence::tests::unnamed_and_non_face_regions_are_dropped`, `meta::precedence::tests::invalid_region_areas_are_dropped`, `meta::precedence::tests::region_boundaries_are_valid`, `meta::precedence::tests::invalid_only_sidecar_falls_back_to_valid_embedded`. Task 14.1 connects the parsed regions to the hook once that interface exists.
- [ ] 6.2 Implement Live Photo pairing and `GET /assets/{id}/motion` (through `Content::read_for` with the motion video's own asset as `via`, after `view` on the photo); prove with `pairing::tests::heic_mov_pair_by_stem_and_time`, `pair_by_content_identifier`, `long_video_not_paired`, `unpair_on_move`, `eligible_matches_match_motion`, `http::tests::motion_denied_is_404_problem`, `motion_streams_the_paired_clip`, `motion_range_returns_partial_content`, `private_clip_of_a_shared_still_is_404`, `album_viewer_of_the_still_only_is_404`, `unpaired_or_stale_pairing_is_404`, `unready_clip_is_404`, `hidden_still_needs_step_up_for_motion`, `motion_source_unavailable_is_503_with_retry_after`, `denied_caller_with_offline_source_still_gets_404`.
- [x] 6.3 Serialize sidecar pairing and file deletion per household with a transaction advisory lock taken before the first write to assets or sidecar rows (D3, "Sidecar ownership"); prove with `ingest::tests::parallel_photo_arrivals_leave_the_preferred_owner_in_either_commit_order`, `ingest::tests::a_sidecar_and_a_photo_arriving_together_pair_in_either_commit_order`, `ingest::tests::deleting_a_sidecars_old_owner_while_a_new_photo_takes_it_cannot_deadlock`.
- [x] 6.4 Make the pairing recovery extract the sidecar's current owner even when the owner does not change (D3, "Pairing recovery"); prove with `ingest::tests::recovery_extracts_an_owner_that_does_not_change`.
- [x] 6.5 Drop the metadata write of an extraction whose sidecar observation went stale: it writes only while the asset's effective sidecar file and version are still the ones it read (D3, `photos.extract`); and enqueue a fresh extraction of the same version while the asset is still pending, so a pairing change that enqueues none cannot leave it stuck; prove with `extract::tests::extraction_writes_only_while_its_sidecar_observation_is_current`, `extract::tests::the_newer_extraction_writes_what_the_dropped_attempt_would_not`, `extract::tests::a_dropped_extraction_enqueues_the_one_that_reads_the_current_sidecar` and `extract::tests::an_extraction_of_an_asset_that_moved_on_writes_nothing_and_enqueues_nothing`.

## 7. Sandboxed decoding and derivatives

Requires: blob-storage group 1 ("Contract types in stube-sdk"), blob-storage group 5 ("Reference, release and charges"), music group 2 ("Scratch provider in stube"), distribution group 11 ("Server image").
Requires: files group 34 ("Core: writes from job and event scopes")

- [ ] 7.1 Implement `derive::sandbox` (child processes, rlimits, timeout, network isolation, pixel check); prove with `sandbox::tests::kills_on_timeout`, `refuses_over_max_pixels_before_decode`, `no_network_in_child` (Linux only), `memory_limit_fails_decode`; also `sandbox::tests::child_cannot_read_scratch_sibling_or_master_key`, `child_env_has_no_parent_variables`, `child_cannot_read_parent_proc_environ`, `ffmpeg_cannot_open_other_paths`, `no_landlock_fails_closed`, `weak_sandbox_flag_reported_in_status`, `stube_photos_sandbox::tests::output_policy_handles_truncate_but_not_symlinks_or_cross_directory_reparenting`, `stube_photos_sandbox::tests::toolchain_ancestors_are_read_only`, `stube_photos_sandbox::tests::decoder_cannot_signal_or_escape_the_cancellable_process_group`, `stube_photos_sandbox::tests::resolves_the_elf_loader_for_exact_tool_execution`, `derive::output::tests::refuses_symlink_outputs_without_reading_the_target`, `derive::output::tests::output_reads_remain_anchored_after_directory_path_replacement`, `derive::output::tests::refuses_fifo_outputs_without_blocking`, and `derive::output::tests::accepts_bounded_regular_outputs_and_rejects_directories`.
- [ ] 7.2 Implement `photos.derive` (thumb, preview, poster, extra formats, ThumbHash, metadata stripping, blob put/reference/release, failure codes); prove with `extract::tests::derive_worker_persists_decodable_thumbnail_for_pending_photo` (including retry from a failed asset), `extract::tests::derive_worker_persists_decodable_thumbnail_for_pending_video`, `derive::tests::heic_oriented_sizes`, `no_upscale`, `derive::tests::stored_display_dimensions_are_not_oriented_a_second_time`, `derive::tests::thumbhash_is_generated_once_from_the_primary_webp_thumbnail`, `derive::tests::scratch_capacity_distinguishes_oversize_from_temporary_pressure`, `extract::tests::png_without_exif_persists_raster_dimensions_for_derivation`, `ingest::tests::restore_requeues_extraction_for_a_pending_asset`, `jobs::tests::complete_in_after_cancellation_rolls_back_handler_tx`, `video_poster_at_one_second`, `avif_variant_when_configured`, `raw_uses_embedded_preview`, `outputs_have_no_exif`, `regeneration_releases_old_blobs`, `failure_sets_error_code`, `charged_to_household`, `receipt_reference_in_job_scope`, `external_file_gets_blake3`, `preview_ready_called_in_final_tx`.
- [ ] 7.3 Add `GET /assets/{id}/thumbnail/{variant}` with negotiation and caching (D6); prove with `http::tests::accept_avif_served`, `fallback_to_primary_format`, `immutable_with_matching_v`, `if_none_match_304`, `pending_is_derivative_unavailable_problem`, `denied_thumbnail_is_404_problem`.
- [ ] 7.4 Add Photos' lines to `deploy/image/runtime-packages.txt` (`libvips-tools` with libheif, libde265, libavif, libwebp, libjpeg-turbo, libraw, and the AV1 encoder plugin; `ffmpeg`) (scope `ci`); prove with `scripts.tests.test_check_deploy.ImageRulesTest.test_photos_runtime_includes_av1_encoder_and_media_tools` and a container smoke check that `vips --vips-config` lists heif and `ffprobe -version` runs.

## 8. Stube XMP sidecar writes

Requires: blob-storage group 5 ("Reference, release and charges").
Requires: files group 34 ("Core: writes from job and event scopes")

- [ ] 8.1 Implement `photos.sidecar` (debounced, receipt-referenced, hint `<path>.xmp`, previous blob released); prove with `sidecar::tests::edit_writes_sidecar_with_path_hint`, `five_edits_one_current_blob`, `external_mount_untouched`, `album_titles_not_in_shared_sidecar`, `named_regions_from_hook_written`, `favourites_never_written`.

## 9. Offline geocoding and map

Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)").
Requires: distribution group 12 ("ML wiring, model fetch and geo data")

- [ ] 9.1 Add the GeoNames (`cities1000`, `admin1CodesASCII`, `countryInfo`) and Natural Earth basemap entries (URL with an immutable revision, SHA-256, licence, target `photos/geonames/` or `photos/basemap/`) to `deploy/image/datasets.lock`, and map `[modules.photos.geocoding] dataset` and `[modules.photos.map] basemap` to `/data/photos/geonames/` and `/data/photos/basemap/` (scope `ci`); prove with `scripts/tests/test_check_deploy.py::test_photos_dataset_entries_are_pinned` and `config::tests::geo_defaults_match_distribution_layout`.
- [ ] 9.2 Implement `geo::Geocoder` (loader for the `/data/photos/geonames/` layout of distribution's geo-data fetch, k-d tree, 50 km rule; no download step) and recurring `photos.geocode-backfill`; prove with `geo::tests::ljubljana`, `ocean_has_no_city`, `missing_dataset_disables`, `backfill_fills_names_once`, `no_outbound_connections`.
- [ ] 9.3 Add `GET /map/clusters`, `GET /map/config`, `GET /map/basemap`; prove with `map::tests::world_counts_sum`, `street_level_singletons`, `antimeridian_box`, `private_location_excluded`, `invalid_box_is_validation_problem`, `link_principal_is_403_problem`, `tile_url_only_when_configured`, `basemap_absent_is_404_problem`, `basemap_read_from_data_photos_basemap`, `unauthenticated_is_401_problem`.

## 10. Asset reads, originals and lookup

Requires: api-gateway group 11 ("Sealed cursors (scope `server`)"), authorization group 6 ("Listing"), files group 2 ("Core: object content service").

- [x] 10.1a Add `GET /assets/{id}` over one `assets::get_asset` service with link-principal field stripping (no `location`, `place`, `source`, `file_path` or folder for links; no `source`, `file_path` or folder without `library`); prove with `assets::tests::owner_reads_asset`, `invisible_asset_is_404_problem`, `denied_reads_are_404_problem` (other household, unknown, trashed and paired-clip ids), `hidden_asset_is_404_without_flag`, `hidden_asset_with_flag_needs_step_up`, `hidden_asset_with_flag_and_recent_auth_reads`, `link_principal_gets_no_location_or_files_metadata`, `link_principal_other_asset_is_404_problem`, `asset_viewer_share_gets_no_source_file_or_path`, `bad_id_is_validation_problem`. `photos_get_asset` and `parity::photos_get_asset_matches_rest` (18.1) call the same service and stay with group 18.
- [ ] 10.1b Add `GET /assets` (filters, sealed cursors) and `GET /assets/by-file/{file_id}`, and the album cases of `GET /assets/{id}` once albums exist (group 13); prove with `http::tests::cursor_of_other_user_is_validation_problem`, `asset_link_never_sees_location`, `by_file_resolves_asset`, `album_only_viewer_gets_no_source_file_or_path`.
- [ ] 10.2 Add `GET /assets/{id}/original` (`Content::read_for` with the asset as `via`, Range, link download rule, `files:mount-unavailable` → `source-unavailable`) and `POST /assets/lookup` (BLAKE3); prove with `http::tests::ranged_original_206`, `album_viewer_downloads_without_file_access`, `read_for_passes_asset_as_via`, `link_without_download_is_403_problem`, `asset_link_downloads_original`, `offline_mount_is_source_unavailable_problem`, `lookup_maps_visible_blake3_only`, `lookup_over_1000_is_validation_problem`.

## 11. Asset edits, per-account state and reprocess

Requires: api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)").

- [ ] 11.1 Add `PATCH /assets/{id}` (overrides, `If-Match`, revision, event, sidecar enqueue, search re-submit); prove with `http::tests::edit_description_bumps_revision`, `stale_if_match_is_412_problem`, `album_viewer_edit_is_403_problem`, `invisible_edit_is_404_problem`, `invalid_lat_is_validation_problem`, `retried_edit_replays`.
- [ ] 11.2 Add `POST /assets/state` and the hidden rules (step-up, `include_hidden`); prove with `state::tests::favourite_only_for_caller`, `mixed_visibility_reports_not_found`, `hidden_view_needs_recent_auth_step_up_problem`, `hidden_asset_404_without_flag`, `link_principal_state_is_403_problem`, `retried_state_replays`, `state_change_publishes_no_event`; also `hidden::tests::thumbnail_original_motion_resource_byfile_404_for_hider`, `resolver_omits_hidden_for_hider`, `core_search_drops_hiders_hidden_asset`, `other_member_still_finds_it`.
- [ ] 11.3 Add `POST /assets/{id}/reprocess`; prove with `http::tests::reprocess_returns_job`, `viewer_reprocess_is_403_problem`, `retried_reprocess_same_job`.

## 12. Timeline buckets

Requires: authorization group 6 ("Listing").

- [x] 12.1 Implement the visible set (D9, `library`, views, `max_library_set`) and bucket aggregation with etags and a pre-aggregate 30 s cache keyed by visible ids, view/kind, ACL epoch, Photos revision and caller state revision; missing state uses version `0`. Bypass the shared cache for transactions with an assigned PostgreSQL transaction ID so uncommitted results cannot be published across transactions. Prove with `timeline::tests::shared_folder_in_both_timelines`, `album_only_not_in_timeline`, `private_photo_never_counted`, `unshare_changes_etags_without_event`, `other_members_state_does_not_change_etag`, `first_favourite_changes_callers_timeline_etag`, `repeated_request_skips_bucket_aggregation`, `asset_change_invalidates_cached_buckets`, `rolled_back_state_is_not_cached_when_revision_is_reused`, `over_limit_is_library_too_large_problem`.
- [x] 12.2 Add `GET /timeline/buckets` and `GET /timeline/buckets/{key}` with ETag/304; prove with `http::tests::twenty_years_of_buckets`, `bucket_list_304`, `one_add_changes_one_bucket`, `bucket_contents_are_ordered_and_compact`, `invalid_view_is_validation_problem`, `bucket_13_is_validation_problem`, `empty_month_is_empty`, `link_timeline_is_403_problem`, `hidden_view_step_up_problem`.

## 13. Albums

Requires: search-and-activity group 2 ("Activity contracts and WIT"), authorization group 11 ("Share links: create, list, revoke"), identity group 25 ("Share-link tokens").

- [ ] 13.1 Add migration `0002_albums.sql` and the album service (create, read, patch, delete, list with counts and roles, activities, events); prove with `albums::tests::create_makes_owner_and_activity`, `guest_create_is_403_problem`, `admin_private_album_is_404_problem`, `viewer_rename_is_403_problem`, `editor_delete_is_403_problem`, `stale_rename_is_412_problem`, `blank_title_is_validation_problem`, `retried_create_one_album`, `delete_keeps_assets_and_revokes_links`.
- [ ] 13.2 Add item add/remove/list (limits, `in_album` tuples, skipped reasons, sort, trashed exclusion); prove with `albums::tests::add_skips_invisible`, `viewer_sees_added_private_photo`, `viewer_add_is_403_problem`, `album_limit_problem`, `retried_add_one_activity`, `remove_hides_from_album_only_viewer`, `trashed_item_not_listed`; also `albums::tests::view_only_asset_add_is_skipped_forbidden`, `album_only_asset_cannot_be_added_elsewhere`, `curation_check_removes_after_share_revoked`, `curation_check_dedups_per_household`, `owner_with_curate_unaffected`. When the adder holds `share` on both files of a still with a paired clip, record motion-only companion access for the clip, bound to this album item, with provenance distinct from any independent access to the clip, and album links still need `link_allow_download` (missing: 404); it depends on scoped content-read support (motion-only, not `view`) from authorization and the content service, which does not exist yet (design "Live Photo clips in shares"); add, as future tests, `albums::tests::add_still_carries_clip_only_with_share_on_both`, `companion_not_counted_or_listed`, `removing_still_removes_companion`, `curation_check_removes_companion_without_share_on_clip`, `independent_clip_item_survives_companion_removal` and `retried_add_carries_one_companion`, `unpairing_ends_album_companion_motion`, `repair_does_not_restore_album_companion` and `still_only_album_item_motion_is_404`; the carried clip is a motion-only companion of the still's item, not an album entry.
- [ ] 13.3 Implement link-principal behaviour for album and single-asset links (`link_allow_download`, `link_show_location`, no faces, never location for single assets) end to end with redeemed links; prove with `links::tests::link_lists_album_and_previews`, `link_original_denied_without_download`, `link_other_asset_is_404_problem`, `revoked_link_is_401_problem`, `single_asset_link_creation_needs_share`, `single_asset_link_retried_once`. When the creator holds `share` on both files of a still with a paired clip, record motion-only companion access for the clip, bound to this link, with provenance distinct from any independent access to the clip; it depends on authorization's share-links group and on scoped content-read support (motion-only, not `view`) that does not exist yet; add, as future tests, `links::tests::single_asset_link_carries_clip_only_with_share_on_both`, `link_companion_is_motion_only`, `revoked_link_ends_companion_motion`, `existing_link_unchanged_after_pairing` and `unpairing_ends_link_companion_motion` and `repair_does_not_restore_link_companion`; motion-only scope also needs a content-read capability that does not exist yet.

## 14. Intelligence hook and face settings

Requires: core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)").

- [ ] 14.1 Define `PhotoIntelligence`, `IntelligenceInfo`, `Wants`, `DocExtras`, `PhotosStore` (D13), append the implementation's migrations after 0002, merge its contributions, call `preview_ready` from `photos.derive` and `asset_deleted` on deletion, and add the fake implementation to `stube-testkit` (moved from 1.3); prove with `intelligence::tests::preview_ready_called_with_wants`, `not_called_without_impl`, `impl_migrations_follow_photos`, `store_preview_returns_jpeg`, `resubmit_documents_bumps_revision`, `sidecars_changed_enqueues_sidecar_job`.
- [ ] 14.2 Add the household settings `face_recognition` and `semantic_search` to the `SettingsSchema`; prove with `settings::tests::faces_default_off`, `member_cannot_enable_faces_is_403_problem`, `retried_settings_patch_replays`.

## 15. Person filter

- [ ] 15.1 Add `person=` to `GET /assets`, the bucket contents and `GET /search` through the hook's `person_assets` intersected with the visible set; prove with `people::tests::person_filter_returns_visible_assets_only`, `guest_person_filter_is_404_problem`, `person_filter_without_impl_is_404_problem`, `parity::photos_list_assets_person_filter_matches_rest`.

## 16. Search source, facade and status

Requires: search-and-activity group 1 ("Search contracts in stube-sdk"), search-and-activity group 7 ("Semantic search and fusion").

- [ ] 16.1 Contribute `SearchSource`s with `DocumentSource` paging and document building with the hook's `document_extras` (D14); prove with `search::tests::place_names_in_body`, `no_person_data_in_asset_documents`, `embedding_only_when_semantic_on`, `wrong_dimension_embedding_dropped`, `motion_partner_not_indexed`, `album_document`; also `search::tests::no_folder_path_in_body`.
- [ ] 16.2 Add `GET /search` facade and `GET /status`; prove with `http::tests::lexical_search_items`, `semantic_without_impl_is_semantic_unavailable_problem`, `hidden_excluded_for_caller`, `link_search_is_403_problem`, `status_counts_pending`, `status_intelligence_section_from_hook`, `status_intelligence_null_without_impl`, `status_unauthenticated_is_401_problem`.

## 17. Object resolution, client surface, settings and membership cleanup

Requires: core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"), identity group 27 ("Household, membership and token events").

- [ ] 17.1 Contribute `ObjectResolver`s, `ClientSurface`, `SettingsSchema` (D19) and the asset `SnapshotSource`; prove with `resolve::tests::invisible_asset_in_not_found`, `surface::tests::routes_are_module_qualified`, `open_with_image_and_video`, `snapshot::tests::pages_assets_in_id_order`.
- [ ] 17.2 Handle `dev.stube.core.membership.removed` with `photos.member-removed` (D20); prove with `members::tests::family_album_transferred_to_owner`, `departed_state_deleted`.

## 18. MCP tools, resources and parity

Requires: mcp-host group 6 ("Core tools and parity harness"), mcp-host group 9 ("Confirmation of destructive tools"), mcp-host group 10 ("Idempotency over MCP"), mcp-host group 11 ("Resources and prompts").

- [x] 18.1a Contribute `photos_get_asset` as a `ToolSpec` that calls `assets::get_asset` with the REST route's authorization, serialization and `rest_counterpart`, with no `ParityExemption`; prove with `photos_parity::photos_get_asset_matches_rest` (owner, asset-only sharee, no access, other household and hidden, equal over REST and `/mcp`), `photos_parity::malformed_or_foreign_type_id_is_validation_problem_over_mcp` and `photos_parity::link_principal_is_refused_over_mcp_and_stripped_over_rest`.
- [ ] 18.1b Contribute the remaining asset, timeline, map, search and status `ToolSpec`s with `ParityCase`s; prove with `photos_list_assets_matches_rest`, `photos_set_state_matches_rest`, `photos_update_asset_matches_rest`, `photos_lookup_matches_rest`, `photos_timeline_matches_rest`, `photos_timeline_bucket_matches_rest`, `photos_map_clusters_matches_rest`, `photos_search_matches_rest`, `photos_status_matches_rest`, `photos_reprocess_matches_rest`.
- [ ] 18.2 Contribute the album `ToolSpec`s (destructive annotations, exposures) and the `photos/asset` and `photos/album` resources with `ParityExemption`s for the binary and helper routes; prove with `parity::photos_create_album_matches_rest`, `photos_add_to_album_matches_rest`, `photos_list_albums_matches_rest`, `mcp::tests::delete_album_requires_confirmation`, `asset_resource_is_preview_jpeg`, `asset_resource_denied_is_not_found`, `no_person_tools_from_photos`, and the parity coverage test passing.

## 19. Exporter

Requires: core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)"), files group 17 ("Export and purge").

- [ ] 19.1 Implement the `Exporter` (Data portability: `library.jsonl`, album folders with `album.json` and XMP including MWG regions from the hook); prove with `export::tests::household_album_folder_with_sidecars`, `account_export_only_own_state`, `external_original_not_included`, `no_embeddings_or_derivatives`, `album_title_sanitised`, `mwg_regions_in_album_sidecars`; also `export::tests::dotdot_and_backslash_names_stay_in_album_folder`, `album_json_links_stay_under_files`, `duplicate_safe_names_get_suffix`.

## 20. OpenAPI and Dart client (scopes `photos`, `sdk`)

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"), api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)").

- [ ] 20.1 Describe every Photos route with `utoipa` (problem types, ETags, Range, `Idempotency-Key`); prove with `openapi::tests::photos_paths_present` and `every_photos_error_documents_problem_type`.
- [ ] 20.2 Regenerate the Dart client in `clients/` from the OpenAPI document, update apps that consume it (none yet; the Photos app is `mobile-apps`), and verify `make dart-check` passes.

## 21. Web UI: bundle, timeline and scrubber (scope `ui`)

Requires: client-architecture group 4 ("`@stube/sdk`: contract and helpers"), client-architecture group 7 ("`WebBundle` contribution and `stube-web-embed`"), client-architecture group 17 ("Shell implementation of `ModuleContext`").

- [x] 21.1a Scaffold `server/crates/stube-photos/web` as a buildable Svelte 5, Vite and TypeScript workspace package, exporting `mount`/`unmount` and using only `ModuleContext`; keep it unregistered until the timeline is ready. Prove with `web/tests/mount.test.ts` `mounts_and_unmounts_cleanly`, `two_windows_independent` and `sets_title_through_ctx_window`.
- [x] 21.1b After 21.2, embed the built bundle and register its launcher. Prove with the generated-bundle hash test, `stube-web-embed`'s `embeds_every_listed_file`, `stube-web`'s `entry_is_text_javascript_immutable`, and Photos' `registry_accepts_photos_module_with_display_surface` registration test.
- [x] 21.2 Implement the timeline (bucket layout, lazy loading, ThumbHash, etag revalidation on focus and events) and the month scrubber with keyboard support; prove with `timeline.test.ts` `lays_out_unloaded_months_from_counts`, `scrub_loads_only_target_and_neighbours`, `event_refreshes_month_by_etag`, `end_and_pageup_move_focus`, and a Playwright test `timeline_scrubs_100k_fixture`.

## 22. Web UI: viewer, selection and albums (scope `ui`)

Requires: client-architecture group 24 ("Drag and drop and Send to").

- [x] 22.0 Implement the preview viewer opened from the timeline: pointer and keyboard open, `←` and `→` between loaded assets, `Esc` returning focus to the last shown tile, the "Preview unavailable" state and a video poster without playback. It uses no drag and drop, so it does not need client-architecture group 24; prove with `timeline.test.ts` `preview_url_uses_preview_variant`, `viewer.test.ts` `click_opens_preview_of_tile`, `enter_opens_active_tile`, `preview_arrows_and_escape_restore_focus`, `unavailable_preview_shows_message`, `video_shows_poster_without_playback`, `end_button_keeps_focus_at_last_photo`, `viewer_closes_when_shown_asset_disappears`, `viewer_stays_open_while_month_refreshes_unchanged`, `viewer_stays_open_on_unrelated_asset_event`, `viewer_closes_when_month_refresh_fails`, and a Playwright test `viewer_keyboard_focus_returns_to_tile`.
- [x] 22.0a Add the viewer's read-only info panel over `GET /assets/{id}`: an "Info" toggle, the "Details" panel with only the fields the read returned, refetch on navigation without stale metadata and again, without clearing, when the timeline revalidates, the loading and "Details are no longer available" states, keyboard operation and the compact layout; it covers only these read-only fields (no "Show in Files", inline edits, albums, people or originals, which stay in 22.1). Prove with `viewer.test.ts` `info_shows_only_authorized_fields`, `info_follows_navigation_without_stale_metadata`, `late_response_for_previous_asset_is_ignored`, `info_access_loss_shows_unavailable`, `info_refresh_drops_withdrawn_fields_for_same_asset`, `info_refresh_access_loss_shows_unavailable`, `info_toggle_is_keyboard_accessible`, and `browser/viewer-info.browser.test.ts` `info_panel_stacks_below_preview_on_compact_width`, `info_toggle_works_with_enter_and_space`.
- [ ] 22.1 Implement selection and bulk actions (incl. delete through Files) and the viewer (preview/original, video, info panel, inline edits); prove with `selection.test.ts` `shift_click_selects_range`, `delete_disabled_without_permission`, `forbidden_shows_problem_title`, `viewer.test.ts` `arrows_and_escape_restore_focus`, `heic_keeps_preview`, `read_only_hides_edit`, `show_in_files_opens_file`.
- [ ] 22.2 Implement the albums views, share dialog (album and single-asset links) and drop targets accepting `photos/asset` and `files/file`, with tiles draggable carrying both ids; prove with `albums.test.ts` `drop_assets_adds_to_album`, `drop_files_maps_by_file_and_skips_pdf`, `view_only_album_refuses_drop`, `drag_payload_has_asset_and_file_ids`, `share_dialog_creates_link_with_options`, `single_photo_link_warns_about_location`.

## 23. Web UI: map, people, search, shared album and phone layout (scope `ui`)

Requires: client-architecture group 26 ("Compact mode").
Requires: client-architecture group 38 ("Public share page")

- [ ] 23.1 Implement map (MapLibre CSP build with a same-origin worker file and bundle CSS, offline basemap, configured tiles, clusters), people on photo-intelligence's `/api/photos/v1/persons` API (grid, rename, hide, merge by drag, "Not this person", faces-off explanation, hidden for guests) and search views; prove with `map.test.ts` `uses_offline_basemap_by_default`, `worker_url_is_same_origin`, a Playwright test `map_renders_under_shell_csp_without_violations`, `people.test.ts` `merge_by_drop_after_confirm`, `faces_off_shows_explanation`, `hidden_for_guest`, `hidden_without_intelligence`, `search.test.ts` `semantic_toggle_hidden_without_impl`.
- [ ] 23.2 Implement the link views (album and single photo) mounted by client-architecture's public share page, and the phone layout; prove with `share.test.ts` `link_view_has_no_navigation_or_download`, `single_photo_link_has_no_location`, `expired_link_shows_problem_title`, `phone.test.ts` `bottom_tabs_at_390px`.

## 24. Skills, integration and verification (scopes `photos`, `openspec`)

- [ ] 24.1 Update `.claude/skills/stube-module/SKILL.md` (derived-data pattern: `content_reads` and `Content::read`/`read_for`, `Grant::Receipt` derivatives in job scope, purge with owner; helper crates such as `stube-xmp`; runtime packages in `deploy/image/runtime-packages.txt`) and `.claude/skills/stube-ui/SKILL.md` (a module web bundle lives in its crate's `web/` folder and is embedded at build time); verify with a review that both skills name the new patterns.
- [ ] 24.2 Add the end-to-end test `server/crates/stube/tests/photos.rs`: upload three images and a Live Photo through the fake Files module, wait for `ready`, check timeline buckets, an album shared by link and with a member (notification), a single-asset link, the person filter with the fake intelligence hook, search by place, and household export contents for two members with different access; verify it passes.
- [ ] 24.3 Run `make check` and the project `verify` skill; both pass.

## QuickTime capture-time correction

- [x] Prove zero and adjacent movie-header timestamps with `zero_movie_time_is_absent`, and the Files fallback with `extraction_falls_back_to_files_mtime`.
- [x] Prove scoped recovery and date override preservation with `snapshot_recovers_zero_movie_time`.
- [x] Run make check and the verify skill.

## XMP space pairing (SA-1 – SA-4)

- [x] SA-1: Add migration `0004_space_id.sql` (`space_id uuid` nullable on `m_photos.assets` and `m_photos.sidecar_files`); prove with `migrations::tests::photos_tables_enforce_tenant_rls`.
- [x] SA-2: Thread `space_id` through ingestion, extraction and pairing; prove with `ingest::tests::space_id_set_on_snapshot`, `extract::tests::sidecar_in_different_space_not_paired`.
- [x] SA-3: Pre-derivative sidecar identity guard in `photos.derive` and `fail_asset`; prove with `derive::tests::derive_stale_guard_success_path_preserves_derivatives_and_blob_refs` (success path: guard fires before derivative mutation, existing rows and blob hashes preserved, extract enqueued) and `derive::tests::fail_asset_stale_identity_guard_preserves_derivatives` (failure path: stale permanent failure suppressed, existing derivative rows preserved).
- [x] SA-4: Split space hydration into snapshot backfill subscriber (`photos.space.hydration.v1`) and live restore subscriber (`photos.space.hydration.restore.v1`); durable stale-pending via `mark_stale_pending` with `SELECT … FOR UPDATE`; live-only enqueue via `enqueue_restored`; prove with `ingest::tests::trashed_contaminated_recovery_first_clears_stale_metadata` and `ingest::tests::trashed_contaminated_restore_first_clears_stale_metadata`.

## Timeline rotated dimensions (#518)

- [x] Stop turning the stored display-oriented width and height a second time for orientations 5–8 in bucket contents; prove with `http::tests::rotated_photo_keeps_display_dimensions_in_bucket`.
- [x] Version the bucket etag so clients holding an etag from before the fix read the bucket again; prove with `timeline::tests::bucket_etags_change_with_the_item_format`.
