# Tasks

Each group is one PR (< ~500 changed lines), commit scope `photos` unless noted. Test names are the failing tests to write first; integration tests use the Postgres harness from `stube-db` and the fake Files module from `stube-testkit` (task 1.3), which publishes `dev.stube.files.*` events, contributes the `dev.stube.files.file` `SnapshotSource`, the `files/file` authz type and a content provider. `Requires:` lines cite core changes (checked by `make spec-check`). `Needs (MVP):` lines name other MVP changes from the brief whose group numbers are not known yet (design.md "Cross-change needs"); they are not machine-checked and are re-written as `Requires:` lines once those changes land.

## 1. Crate scaffold, manifest and configuration

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"), core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)").

- [ ] 1.1 Create `server/crates/stube-photos` (`kind = "module"`, depends on `stube-sdk` only) with the D1 manifest and Cargo feature `photos` in `stube`; prove with `manifest::tests::declares_expected_capabilities`, `registry_accepts_photos_module`, and the architecture check passing.
- [ ] 1.2 Add `config.rs` for `[modules.photos]` (D19 keys, defaults, ranges) and `validate_config` checking tool paths; prove with `config::tests::defaults_apply`, `decode_memory_out_of_range_is_rejected`, `missing_ffmpeg_fails_naming_key`, `unknown_key_fails_startup`.
- [ ] 1.3 Add the fake Files module to `server/crates/stube-testkit` (events, snapshot source, `files/file` type with `view`/`edit`, in-memory content provider with an "offline" switch) for this change's tests; prove with `testkit::fake_files::tests::emits_created_with_version`.

## 2. Asset schema and authorization types

Requires: core-foundation group 8 ("`stube-db`: tenancy and transactions"), authorization group 2 ("Schema compiler, built-ins and configuration").

- [ ] 2.1 Add migration `0001_photos.sql` (assets, overrides, account state, derivatives, sidecar tables; D18) using only the core helpers; prove with `migrations::tests::photos_tables_enforce_tenant_rls`, `asset_unique_per_file`, and the core-foundation startup invariant check passing.
- [ ] 2.2 Contribute `photos/asset`, `photos/album`, `photos/person` `AuthzTypeDef`s (D7); prove with `authz::tests::library_follows_file_view`, `album_viewer_sees_items`, `admin_cannot_view_private_album`, `link_viewer_sees_only_album_items`, `guest_cannot_edit_person`.

## 3. stube-xmp helper crate (scope `photos`)

- [ ] 3.1 Create `server/crates/stube-xmp` (`kind = "helper"`) parsing XMP packets and sidecars (dc, exif, xmp, photoshop, MWG regions) with size and depth limits; prove with `parse::tests::reads_lightroom_sidecar`, `reads_darktable_sidecar`, `reads_mwg_face_regions`, `truncates_packet_over_limit`, `rejects_entity_expansion`.
- [ ] 3.2 Add the writer producing the D5 sidecar; prove with `write::tests::round_trips_description_date_gps_rating_regions`, `output_is_valid_rdf_xml`, `escapes_user_text`.

## 4. Metadata parsers and capture-time precedence

- [ ] 4.1 Implement `meta::exif` and `meta::video` on `nom-exif` (JPEG, HEIF/AVIF, PNG, TIFF/RAW, ISO BMFF, Matroska) with the 4 MiB header limit; prove with fixture tests `exif::tests::iphone_heic`, `pixel_jpeg_with_offset`, `nikon_nef`, `video::tests::iphone_mov_location_and_creationdate`, `mp4_moov_at_end_needs_ranged_read`.
- [ ] 4.2 Implement `meta::time` (D4 candidates, GPS-derived offset, filename patterns) and field precedence; prove with `time::tests::offset_from_exif`, `offset_from_gps_time`, `filename_pattern_pixel`, `mtime_fallback`, `precedence::tests::sidecar_beats_embedded`, `override_beats_all`, `camera_junk_description_ignored`.

## 5. Ingestion subscriber and asset lifecycle

Requires: jobs-and-events group 11 ("Event outbox"), jobs-and-events group 13 ("Router and delivery lanes"), jobs-and-events group 21 ("Snapshot backfill"), blob-storage group 5 ("Reference, release and charges").
Needs (MVP): `files` file and folder events with snapshots and the `files/file` authz type (N2, N3).

- [ ] 5.1 Add subscriber `photos.files` (`backfill: true`) creating and updating asset rows, `source` tuples and `asset.created` events; prove with `ingest::tests::created_event_makes_pending_asset`, `snapshot_backfill_indexes_existing_files`, `redelivery_is_idempotent`, `non_media_ignored`, `external_file_indexed`, `disabled_module_creates_nothing`.
- [ ] 5.2 Handle `updated`, `moved`, `trashed`, `restored`, `deleted` and folder events (D3), including `remove_object`, blob release and `asset.deleted`; prove with `lifecycle::tests::new_version_keeps_overrides`, `move_updates_path_without_extract`, `trashed_hidden_everywhere`, `restore_keeps_albums`, `delete_releases_blobs_and_tuples`, `folder_move_rewrites_prefix`.

## 6. Extraction job, sidecar pairing and Live Photos

Requires: jobs-and-events group 3 ("Enqueue, dedup and fairness").
Needs (MVP): `files` object-content read service (N1).

- [ ] 6.1 Implement `photos.extract` reading headers through the content service, applying D4, pairing sidecar files; prove with `extract::tests::sets_metadata_and_enqueues_derive`, `late_sidecar_reextracts_image`, `offline_mount_retries`, `changed_version_restarts`, `oversized_xmp_truncated_not_failed`.
- [ ] 6.2 Implement Live Photo pairing and `GET /assets/{id}/motion`; prove with `pairing::tests::heic_mov_pair_by_stem_and_time`, `pair_by_content_identifier`, `long_video_not_paired`, `unpair_on_move`, `http::tests::motion_denied_is_404_problem`.

## 7. Sandboxed decoding and derivatives

Requires: blob-storage group 1 ("Contract types in stube-sdk"), blob-storage group 5 ("Reference, release and charges").
Needs (MVP): `distribution` image with libvips and ffmpeg and the `scratch` provider (N6).

- [ ] 7.1 Implement `derive::sandbox` (child processes, rlimits, timeout, network isolation, pixel check); prove with `sandbox::tests::kills_on_timeout`, `refuses_over_max_pixels_before_decode`, `no_network_in_child` (Linux only), `memory_limit_fails_decode`.
- [ ] 7.2 Implement `photos.derive` (thumb, preview, poster, extra formats, ThumbHash, metadata stripping, blob put/reference/release, failure codes); prove with `derive::tests::heic_oriented_sizes`, `no_upscale`, `video_poster_at_one_second`, `avif_variant_when_configured`, `raw_uses_embedded_preview`, `outputs_have_no_exif`, `regeneration_releases_old_blobs`, `failure_sets_error_code`, `charged_to_household`.
- [ ] 7.3 Add `GET /assets/{id}/thumbnail/{variant}` with negotiation and caching (D6); prove with `http::tests::accept_avif_served`, `fallback_to_primary_format`, `immutable_with_matching_v`, `if_none_match_304`, `pending_is_derivative_unavailable_problem`, `denied_thumbnail_is_404_problem`.

## 8. Stube XMP sidecar writes

Requires: blob-storage group 5 ("Reference, release and charges").

- [ ] 8.1 Implement `photos.sidecar` (debounced, receipt-referenced, hint `<path>.xmp`, previous blob released); prove with `sidecar::tests::edit_writes_sidecar_with_path_hint`, `five_edits_one_current_blob`, `external_mount_untouched`, `album_titles_not_in_shared_sidecar`.

## 9. Offline geocoding and map

Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)").
Needs (MVP): `distribution` GeoNames extract and Natural Earth basemap (N6).

- [ ] 9.1 Implement `geo::Geocoder` (dataset loader with checksum, k-d tree, 50 km rule) and recurring `photos.geocode-backfill`; prove with `geo::tests::ljubljana`, `ocean_has_no_city`, `missing_dataset_disables`, `backfill_fills_names_once`, `no_outbound_connections`.
- [ ] 9.2 Add `GET /map/clusters`, `GET /map/config`, `GET /map/basemap`; prove with `map::tests::world_counts_sum`, `street_level_singletons`, `antimeridian_box`, `private_location_excluded`, `invalid_box_is_validation_problem`, `link_principal_is_403_problem`, `tile_url_only_when_configured`, `unauthenticated_is_401_problem`.

## 10. Asset reads, originals and lookup

Requires: api-gateway group 11 ("Sealed cursors (scope `server`)"), authorization group 6 ("Listing").

- [ ] 10.1 Add `GET /assets/{id}`, `GET /assets` (filters, sealed cursors) and `GET /assets/by-file/{file_id}` with link-principal field stripping; prove with `http::tests::owner_reads_asset`, `invisible_asset_is_404_problem`, `other_household_is_404_problem`, `cursor_of_other_user_is_validation_problem`, `link_principal_sees_no_location`, `by_file_resolves_asset`.
- [ ] 10.2 Add `GET /assets/{id}/original` (Range, link download rule, `source-unavailable`) and `POST /assets/lookup`; prove with `http::tests::ranged_original_206`, `album_viewer_downloads_without_file_access`, `link_without_download_is_403_problem`, `offline_mount_is_source_unavailable_problem`, `lookup_maps_visible_hashes_only`, `lookup_over_1000_is_validation_problem`.

## 11. Asset edits, per-account state and reprocess

Requires: api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)").

- [ ] 11.1 Add `PATCH /assets/{id}` (overrides, `If-Match`, revision, event, sidecar enqueue, search re-submit); prove with `http::tests::edit_description_bumps_revision`, `stale_if_match_is_412_problem`, `album_viewer_edit_is_403_problem`, `invisible_edit_is_404_problem`, `invalid_lat_is_validation_problem`, `retried_edit_replays`.
- [ ] 11.2 Add `POST /assets/state` and the hidden rules (step-up, `include_hidden`); prove with `state::tests::favourite_only_for_caller`, `mixed_visibility_reports_not_found`, `hidden_view_needs_recent_auth_step_up_problem`, `hidden_asset_404_without_flag`, `link_principal_state_is_403_problem`, `retried_state_replays`, `state_change_publishes_no_event`.
- [ ] 11.3 Add `POST /assets/{id}/reprocess`; prove with `http::tests::reprocess_returns_job`, `viewer_reprocess_is_403_problem`, `retried_reprocess_same_job`.

## 12. Timeline buckets

Requires: authorization group 6 ("Listing").

- [ ] 12.1 Implement the visible set (D9, `library`, views, `timeline_include_shared`, `max_library_set`) and bucket aggregation with etags and the 30 s cache; prove with `timeline::tests::shared_folder_in_both_timelines`, `album_only_not_in_timeline`, `private_photo_never_counted`, `only_own_setting`, `unshare_changes_etags_without_event`, `other_members_state_does_not_change_etag`, `over_limit_is_library_too_large_problem`.
- [ ] 12.2 Add `GET /timeline/buckets` and `GET /timeline/buckets/{key}` with ETag/304; prove with `http::tests::twenty_years_of_buckets`, `bucket_list_304`, `one_add_changes_one_bucket`, `invalid_view_is_validation_problem`, `bucket_13_is_validation_problem`, `empty_month_is_empty`, `link_timeline_is_403_problem`, `hidden_view_step_up_problem`.

## 13. Albums

Requires: search-and-activity group 2 ("Activity contracts and WIT"), authorization group 11 ("Share links: create, list, revoke"), identity group 25 ("Share-link tokens").

- [ ] 13.1 Add migration `0002_albums.sql` and the album service (create, read, patch, delete, list with counts and roles, activities, events); prove with `albums::tests::create_makes_owner_and_activity`, `guest_create_is_403_problem`, `admin_private_album_is_404_problem`, `viewer_rename_is_403_problem`, `editor_delete_is_403_problem`, `stale_rename_is_412_problem`, `blank_title_is_validation_problem`, `retried_create_one_album`, `delete_keeps_assets_and_revokes_links`.
- [ ] 13.2 Add item add/remove/list (limits, `in_album` tuples, skipped reasons, sort, trashed exclusion); prove with `albums::tests::add_skips_invisible`, `viewer_sees_added_private_photo`, `viewer_add_is_403_problem`, `album_limit_problem`, `retried_add_one_activity`, `remove_hides_from_album_only_viewer`, `trashed_item_not_listed`.
- [ ] 13.3 Implement link-principal behaviour (`link_allow_download`, `link_show_location`, no faces, album-only scope) end to end with a redeemed link; prove with `links::tests::link_lists_album_and_previews`, `link_original_denied_without_download`, `link_other_asset_is_404_problem`, `revoked_link_is_401_problem`.

## 14. Intelligence hook and face storage

Requires: core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)").

- [ ] 14.1 Add migrations `0003_people.sql` (persons, faces, person state, crops) and `0004_embeddings.sql`; prove with `migrations::tests::faces_cascade_with_asset`, `person_delete_unassigns_faces`.
- [ ] 14.2 Define `PhotoIntelligence`, `IntelligenceInfo`, `Wants` and `PhotosStore` (D13), call `preview_ready` from `photos.derive`, and add the household settings `face_recognition`, `semantic_search`; prove with `intelligence::tests::preview_ready_called_with_wants`, `not_called_without_impl`, `put_embedding_wrong_dimension_rejected`, `put_embedding_resubmits_document`, `replace_faces_keeps_overlapping_manual`, `assign_auto_skips_manual_and_rejected`.
- [ ] 14.3 Import named MWG regions as manual faces when faces are on; prove with `faces::tests::lightroom_region_creates_manual_face`, `regions_ignored_when_faces_off`.

## 15. People and faces REST

- [ ] 15.1 Add `GET /people`, `GET /people/{id}`, `GET /people/{id}/thumbnail`, `GET /assets/{id}/faces` with the face-visibility rule and `photos.face-crop`; prove with `people::tests::person_visible_through_shared_photo`, `person_on_private_photos_is_404_problem`, `link_people_is_403_problem`, `hidden_person_only_for_hider`, `disabled_reports_enabled_false`.
- [ ] 15.2 Add `PATCH /people/{id}`, `POST /people/{id}/merge`, `PUT /faces/{id}/person`; prove with `people::tests::rename_updates_search_and_sidecars`, `guest_rename_is_403_problem`, `guest_hide_for_self`, `invisible_cover_is_validation_problem`, `stale_person_is_412_problem`, `merge_moves_faces_and_emits_merged`, `merge_into_itself_is_validation_problem`, `invisible_source_is_404_problem`, `retried_merge_replays`, `reject_face_survives_clustering`, `new_person_from_face`, `album_viewer_tag_is_403_problem`, `mutation_when_off_is_faces_disabled_problem`.
- [ ] 15.3 Add `DELETE /faces` and `photos.faces-purge`; prove with `people::tests::purge_deletes_all_face_data`, `member_purge_is_403_problem`, `retried_purge_same_job`.

## 16. Search source, facade and status

Requires: search-and-activity group 1 ("Search contracts in stube-sdk"), search-and-activity group 7 ("Semantic search and fusion").

- [ ] 16.1 Contribute `SearchSource`s with `DocumentSource` paging and document building (D14); prove with `search::tests::place_names_in_body`, `person_names_in_body`, `embedding_only_when_semantic_on`, `motion_partner_not_indexed`, `album_document`.
- [ ] 16.2 Add `GET /search` facade and `GET /status`; prove with `http::tests::lexical_search_items`, `semantic_without_impl_is_semantic_unavailable_problem`, `hidden_excluded_for_caller`, `link_search_is_403_problem`, `status_counts_pending`, `status_unauthenticated_is_401_problem`.

## 17. Object resolution, client surface, settings and membership cleanup

Requires: core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"), identity group 27 ("Household, membership and token events").

- [ ] 17.1 Contribute `ObjectResolver`s, `ClientSurface`, `SettingsSchema` (D19) and the asset `SnapshotSource`; prove with `resolve::tests::invisible_asset_in_not_found`, `person_without_visible_face_not_resolved`, `surface::tests::open_with_image_and_video`, `snapshot::tests::pages_assets_in_id_order`.
- [ ] 17.2 Handle `dev.stube.core.membership.removed` with `photos.member-removed` (D20); prove with `members::tests::family_album_transferred_to_owner`, `departed_state_deleted`.

## 18. MCP tools, resources and parity

Requires: mcp-host group 6 ("Core tools and parity harness"), mcp-host group 9 ("Confirmation of destructive tools"), mcp-host group 10 ("Idempotency over MCP"), mcp-host group 11 ("Resources and prompts").

- [ ] 18.1 Contribute the asset, timeline, map, search and status `ToolSpec`s with `ParityCase`s; prove with `parity::photos_get_asset_matches_rest`, `photos_list_assets_matches_rest`, `photos_set_state_matches_rest`, `photos_update_asset_matches_rest`, `photos_lookup_matches_rest`, `photos_timeline_matches_rest`, `photos_timeline_bucket_matches_rest`, `photos_map_clusters_matches_rest`, `photos_search_matches_rest`, `photos_status_matches_rest`, `photos_reprocess_matches_rest`.
- [ ] 18.2 Contribute the album and people `ToolSpec`s (destructive annotations, exposures) and the `photos/asset` and `photos/album` resources with `ParityExemption`s for the binary and admin routes; prove with `parity::photos_create_album_matches_rest`, `photos_add_to_album_matches_rest`, `photos_list_albums_matches_rest`, `photos_merge_people_matches_rest`, `photos_list_people_matches_rest`, `mcp::tests::delete_album_requires_confirmation`, `asset_resource_is_preview_jpeg`, `asset_resource_denied_is_not_found`, `no_face_purge_tool`, and the parity coverage test passing.

## 19. Exporter

Requires: core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)").

- [ ] 19.1 Implement the `Exporter` (D17 portability: `library.jsonl`, album folders with `album.json` and XMP, `people.json`); prove with `export::tests::household_album_folder_with_sidecars`, `account_export_only_own_state`, `external_original_not_included`, `no_embeddings_or_derivatives`, `album_title_sanitised`.

## 20. OpenAPI and Dart client (scopes `photos`, `sdk`)

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"), api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)").

- [ ] 20.1 Describe every Photos route with `utoipa` (problem types, ETags, Range, `Idempotency-Key`); prove with `openapi::tests::photos_paths_present` and `every_photos_error_documents_problem_type`.
- [ ] 20.2 Regenerate the Dart client in `clients/` from the OpenAPI document, update apps that consume it (none yet; the Photos app is `mobile-apps`), and verify `make dart-check` passes.

## 21. Web UI: bundle, timeline and scrubber (scope `ui`)

Needs (MVP): `client-architecture` web module contract and bundle embedding (N4).

- [ ] 21.1 Scaffold `server/crates/stube-photos/web` (Svelte 5, Vite, TypeScript, SDK package from the import map) exporting `mount`/`unmount` and embed the built bundle; prove with `web/tests/mount.test.ts` `mounts_and_unmounts_cleanly`, `two_windows_independent`, and `bundle::tests::bundle_served_with_hash`.
- [ ] 21.2 Implement the timeline (bucket layout, lazy loading, ThumbHash, etag revalidation on focus and events) and the month scrubber with keyboard support; prove with `timeline.test.ts` `lays_out_unloaded_months_from_counts`, `scrub_loads_only_target_and_neighbours`, `event_refreshes_month_by_etag`, `end_and_pageup_move_focus`, and a Playwright test `timeline_scrubs_100k_fixture`.

## 22. Web UI: viewer, selection and albums (scope `ui`)

Needs (MVP): `client-architecture` drag-and-drop and `open(globalId)` (N4).

- [ ] 22.1 Implement selection and bulk actions (incl. delete through Files) and the viewer (preview/original, video, info panel, inline edits); prove with `selection.test.ts` `shift_click_selects_range`, `delete_disabled_without_permission`, `forbidden_shows_problem_title`, `viewer.test.ts` `arrows_and_escape_restore_focus`, `heic_keeps_preview`, `read_only_hides_edit`, `show_in_files_opens_file`.
- [ ] 22.2 Implement the albums views, share dialog and drop target; prove with `albums.test.ts` `drop_assets_adds_to_album`, `view_only_album_refuses_drop`, `share_dialog_creates_link_with_options`.

## 23. Web UI: map, people, search, shared album and phone layout (scope `ui`)

Needs (MVP): `client-architecture` public share surface and mobile collapse (N5).

- [ ] 23.1 Implement map (MapLibre, offline basemap, configured tiles, clusters), people (grid, rename, hide, merge by drag, "Not this person", faces-off explanation) and search views; prove with `map.test.ts` `uses_offline_basemap_by_default`, `people.test.ts` `merge_by_drop_after_confirm`, `faces_off_shows_explanation`, `search.test.ts` `semantic_toggle_hidden_without_impl`.
- [ ] 23.2 Implement the public shared-album surface and the phone layout; prove with `share.test.ts` `link_view_has_no_navigation_or_download`, `expired_link_shows_problem_title`, `phone.test.ts` `bottom_tabs_at_390px`.

## 24. Skills, integration and verification (scopes `photos`, `openspec`)

- [ ] 24.1 Update `.claude/skills/stube-module/SKILL.md` (derived-data pattern: content reads, `Grant::Receipt` derivatives, purge with owner; helper crates such as `stube-xmp`) and `.claude/skills/stube-ui/SKILL.md` (a module web bundle lives in its crate's `web/` folder and is embedded at build time); verify with a review that both skills name the new patterns.
- [ ] 24.2 Add the end-to-end test `server/crates/stube/tests/photos.rs`: upload three images and a Live Photo through the fake Files module, wait for `ready`, check timeline buckets, an album shared by link, a person merge through MCP, search by place, and household export contents for two members with different access; verify it passes.
- [ ] 24.3 Run `make check` and the project `verify` skill; both pass.
