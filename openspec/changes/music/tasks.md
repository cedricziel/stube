# Tasks

Each group is one PR (< ~500 changed lines). Test names are the failing tests to write first; integration tests use the `stube-db` Postgres harness and the `stube-testkit` fakes. `Requires:` lines cite core and MVP changes and are checked by `make spec-check`; a `TODO-REQUIRES:` line names a group another writer is adding now that is not on origin yet, and becomes a `Requires:` line once it lands. Commit scopes: `core`/`sdk` for the scratch provider, a new `music` scope for the module (added to CLAUDE.md in task 3.1), `ui` for the web bundle.

## 1. Scratch contract in stube-sdk

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)").

- [x] 1.1 Add `stube_sdk::scratch` (`Scratch` trait, `ScratchFile`, `ScratchUsage`, `ScratchError`, `#[non_exhaustive]`) and the capability-gated `ModuleCtx::scratch()`; prove with `ctx::tests::scratch_without_capability_is_capability_error` and `scratch::tests::rel_path_rejects_dot_dot_and_absolute`.
- [x] 1.2 Add the `scratch` WIT host interface and bump `MODULE_CONTRACT_VERSION` to the next minor in landing order (additive; 1.1.0 if nothing else bumped it first, reconciliation F25); prove with `wit::tests::scratch_wit_parses` and `wit::tests::package_version_matches_contract_version`.

## 2. Scratch provider in stube

Requires: core-foundation group 3 ("Configuration (`stube`)"); core-foundation group 12 ("Module lifecycle in the server (`stube`)").

- [x] 2.1 Register the `[scratch]` section (`dir`, `default_quota`, `quotas`) with unknown-module and symlink checks; prove with `scratch::config::tests::unknown_module_in_quotas_fails_startup` and `scratch::config::tests::symlinked_dir_fails_startup`.
- [x] 2.2 Implement the provider: wipe and recreate per-module directories (0700) at startup, `O_NOFOLLOW` component-wise opens, quota accounting on `ScratchFile` writes, `usage()`; register it as the `Scratch` capability provider; prove with `scratch::tests::traversal_is_invalid_path`, `scratch::tests::symlink_inside_dir_is_not_followed`, `scratch::tests::write_beyond_quota_fails_and_keeps_usage`, `scratch::tests::restart_empties_module_dir`, `registry::tests::scratch_capability_has_provider`.

## 3. Music crate scaffold, manifest, config and schema

Requires: core-foundation group 7 ("`stube-db`: pool and migration runner"); core-foundation group 12 ("Module lifecycle in the server (`stube`)").

- [x] 3.1 Create `server/crates/stube-music` (`kind = "module"`, feature `music` in `stube`), the manifest of D2, `validate_config` for `[modules.music]` (D17); add the `music` commit scope to CLAUDE.md and `openspec/config.yaml`; prove with `manifest::tests::declares_capabilities_and_protocol`, `config::tests::cache_larger_than_scratch_quota_is_rejected`, and the architecture check passing with only `stube-sdk` as an internal dependency.
- [x] 3.2 Add migration `0001_music.sql` (D4) using only `core.enable_tenant_isolation`; prove with `migrations::tests::every_table_has_tenant_isolation`, `migrations::tests::passes_schema_only_lexer`, and the core startup invariant check on a migrated database.

## 4. Authorization types, resolvers, client surface and settings

Requires: authorization group 1 ("Contracts in stube-sdk"); core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"); core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)").
Requires: files group 6 ("Authorization types and spaces").

- [x] 4.1 Contribute `music/track`, `music/album`, `music/artist`, `music/playlist` (D7); prove with `authz::tests::track_visible_iff_source_file_visible`, `authz::tests::album_visible_iff_some_track_visible`, `authz::tests::playlist_editor_cannot_delete`, `authz::tests::types_pass_startup_validation`.
- [x] 4.2 Implement the four `ObjectResolver`s, the `ClientSurface` and the account `SettingsSchema`; prove with `resolve::tests::track_summary_has_artist_album_subtitle`, `resolve::tests::invisible_ids_are_not_found`, `surface::tests::open_with_audio_routes_to_play_file`, `settings::tests::max_bitrate_must_be_profile_bitrate`.

## 5. Files subscriber and source rows

Requires: jobs-and-events group 21 ("Snapshot backfill"); jobs-and-events group 13 ("Router and delivery lanes").
Requires: files group 11 ("Trash, restore and purge"); files group 12 ("Events and snapshot source").
Requires: files group 34 ("Core: writes from job and event scopes")

- [x] 5.1 Implement subscriber `music.files` (`backfill: true`): MIME and folder-image filter, version check, upsert of `tracks`/`folder_images` storing only `file_id` plus event metadata (`space`, `parent`, `path`, `name`, `media_type`, `size`, `live`), the `source` tuple through the job/event-scope write path, `music.index` enqueue; prove with `ingest::tests::snapshot_creates_pending_track`, `ingest::tests::non_audio_file_is_ignored`, `ingest::tests::stale_version_is_noop`, `ingest::tests::stores_no_hash_mount_or_host_path`, `ingest::tests::snapshot_with_live_false_is_stored_trashed` (#433).
- [x] 5.2 Handle file renames (`updated` with `changed: ["name"]`: update the fallback title and path, enqueue without re-parse), `moved`, `trashed`, `restored` and `deleted` (reconciliation F8): trash sets `trashed_at` and emits `track.trashed` (30.1); restore clears it and emits `track.created`; delete removes rows and tuples. A completed fallback-title refresh publishes the updated track and search document. Prove with `ingest::tests::file_rename_updates_path_without_reparse`, `ingest::tests::move_keeps_track_id`, `ingest::tests::trash_hides_track_keeps_annotations_and_entries`, `ingest::tests::restore_brings_back_same_id_and_stars`, `ingest::tests::trash_then_restore_out_of_order_converges`, `ingest::tests::delete_removes_track_entries_annotations_and_tuples`, `ingest::tests::delete_keeps_play_meta_without_track`, and `index::tests::fallback_refresh_submits_renamed_track_document`. The shared disabled-subscriber behavior is covered by `server/crates/stube-jobs/tests/lanes.rs::disabled_module_subscriber_not_called`.
- [x] 5.3 Rewrite path prefixes by space on `folder.moved` and on `folder.updated` with `changed` containing `name` or `path`, with data `{id, space, parent, name, path, old_path, old_parent}` (reconciliation F9), in the lane of the file events; pass over events without `old_path` and delete by file ID only (amended with files 38.1). Album refreshes depend on group 8.2 and are deferred until that group registers `music.album-refresh`. Prove with `ingest::tests::folder_move_rewrites_prefix_in_space_only`, `ingest::tests::folder_rename_rewrites_prefix`, `ingest::tests::a_folder_rename_without_its_old_path_is_passed_over`, `ingest::tests::delete_at_the_known_version_removes_the_track`, `files_folder_moves::music_follows_folders`.

## 6. Content reads and ranged adapter

Requires: files group 1 ("SDK: object content contract"); files group 2 ("Core: object content service").

- [x] 6.1 Read all content through `ctx.content().read` with `content_reads: ["files/file"]` in the manifest, mapping `files:mount-unavailable` to `source-unavailable`; prove with `content::tests::managed_and_external_both_read_by_file_id`, `content::tests::offline_mount_is_source_unavailable`, `content::tests::foreign_household_file_is_not_found`, `content::tests::request_scope_checks_callers_view`.
- [x] 6.2 Implement `RangedSource` (`Read + Seek` over `Content::read`, 256 KiB block cache, 64-read cap); prove with `ranged::tests::tag_parse_of_large_flac_reads_under_5_mib` and `ranged::tests::read_cap_exceeded_is_error`.

## 7. Tag reading and normalisation

- [x] 7.1 Implement `tags::read` with `lofty` under parse limits in `spawn_blocking`, producing `TrackTags` and `AudioProps`; prove with fixture tests `tags::tests::id3v24_nul_separated_artists`, `tags::tests::id3v23_txxx_musicbrainz_ids`, `tags::tests::vorbis_repeated_artist_and_genre`, `tags::tests::opus_r128_gain`, `tags::tests::mp4_trkn_disk_and_freeform_atoms`, `tags::tests::flac_prefers_vorbis_over_id3`, `tags::tests::corrupt_id3_is_unreadable`, `tags::tests::oversized_picture_is_skipped`.
- [x] 7.2 Implement normalisation (trim, NUL split, control-character strip, caps, keys, sort names with `ignored_articles`, `artist_separators`, MBID pairing, synced-lyrics detection, `moov`-after-`mdat` detection); prove with `normalise::tests::featuring_not_split_by_default`, `normalise::tests::configured_separator_splits`, `normalise::tests::mbid_count_mismatch_is_ignored`, `normalise::tests::the_beatles_sorts_as_beatles_the`, `normalise::tests::lrc_text_becomes_synced_lyrics`, `normalise::tests::m4a_moov_at_end_requires_seekable_input`.

## 8. Index job and library assembly

Requires: jobs-and-events group 1 ("Contracts in stube-sdk").

- [x] 8.1 Implement job `music.index` (version re-check under `FOR UPDATE`, outcomes of D5, file-name fallbacks, `Unknown Artist`, and normalized tag metadata retained for 8.2); prove with `index::tests::newer_file_version_aborts_done`, `index::tests::untagged_wav_uses_file_and_folder_names`, `index::tests::unreadable_tags_index_as_failed_but_playable`, `index::tests::unavailable_source_retries`.
- [x] 8.2 Implement album keys, artist identity and compilation rules (D6) and job `music.album-refresh` with album/artist tuples and empty-object deletion; prove with `assemble::tests::same_title_different_album_artists_are_two_albums`, `assemble::tests::multi_disc_folders_join_by_album_artist`, `assemble::tests::untagged_folder_with_many_artists_is_various_compilation`, `assemble::tests::mbid_joins_spelling_variants`, `assemble::tests::name_only_artist_upgraded_by_mbid`, `assemble::tests::last_track_removed_deletes_album_and_artist`, `assemble::tests::import_of_500_tracks_refreshes_each_album_once`, `assemble::tests::album_artist_change_advances_album_revision_without_changing_release_identity`, `assemble::tests::unchanged_refresh_does_not_churn_track_revision_but_credit_change_does`, and `ingest::tests::snapshot_creates_pending_track`.

## 9. Artwork

Requires: files group 34 ("Core: writes from job and event scopes")

- [x] 9.1 Implement candidate selection (embedded front cover, other embedded, folder image priority, artist images) and the `artwork` rows with dedup by content hash; prove with `artwork::tests::front_cover_of_lowest_track_wins`, `artwork::tests::folder_png_case_insensitive_fallback`, `artwork::tests::same_embedded_picture_stored_once`, `artwork::tests::artist_image_from_parent_folder`.
- [x] 9.2 Implement job `music.artwork`: decode with a 64-megapixel cap, EXIF orientation, derive 128/300/600/1200 JPEGs with `Blobs::put` and `Grant::Receipt` from the job scope, with path hints; prove with `artwork::tests::derives_four_sizes_without_upscaling`, `artwork::tests::decompression_bomb_is_skipped`, `artwork::tests::metadata_is_stripped`.

## 10. Events, search source, library status and rescan

Requires: search-and-activity group 1 ("Search contracts in stube-sdk"); search-and-activity group 4 ("Index submission and drain").

- [x] 10.1 Declare and publish the `dev.stube.music.*` event types (D13) with revisions as `subject_version` and title-free data; prove with `events::tests::album_created_has_no_title_in_data`, `events::tests::events_commit_with_change_only`, `events::tests::playlist_event_has_no_entry_count`, `events::tests::album_event_has_no_track_count`.
- [x] 10.2 Contribute the four `SearchSource`s with `DocumentSource` paging and submit/remove documents in the changing transactions; prove with `search::tests::track_document_body_has_artists_album_genres`, `search::tests::deleted_track_is_removed`, `search::tests::document_source_pages_all_albums`, `search::tests::album_body_has_no_track_titles`, `search::tests::hidden_track_title_not_in_any_parent_snippet`, `search::tests::hidden_and_trashed_sibling_labels_are_not_searchable_or_snippeted`.
- [x] 10.3 Implement the library-status service and job `music.rescan` with a transactional page cursor and distinct forced-reparse dedup key; prove with `library::tests::status_counts_pending_and_failed_codes`, `library::tests::rescan_reenqueues_every_track_once`, `library::tests::rescan_persists_cursor_with_the_committed_page`, and `ingest::tests::rescan_force_reparse_survives_an_ordinary_pending_index_job`.

## 11. Visible-track set and library REST

Requires: api-gateway group 3 ("stube-gateway: route table and mounts (scope `server`)"); api-gateway group 11 ("Sealed cursors (scope `server`)"); authorization group 6 ("Listing"); mcp-host group 5 ("Tool pipeline"); mcp-host group 6 ("Core tools and parity harness"); client-architecture group 4 ("`@stube/sdk`: contract and helpers"); client-architecture group 7 ("`WebBundle` contribution and `stube-web-embed`"); client-architecture group 17 ("Shell implementation of `ModuleContext`").

- [x] 11.1 Implement the visible-track set (`list_objects` with `all_objects` fast path, no module-level cross-request cache); prove with `visibility::tests::authorized_all_objects_response_skips_id_filter`, `visibility::tests::acl_epoch_change_refreshes_visible_tracks`, `visibility::tests::private_folder_tracks_hidden_from_other_member`, `guest_summaries_exclude_member_only_tracks`, `playlist_and_artist_counts_update_after_structural_file_move`.
- [ ] 11.2 Add `GET /tracks`, `/tracks/{id}`, `/tracks/{id}/lyrics`, `/albums`, `/albums/{id}`, `/artists`, `/artists/{id}`, `/genres`, `/library` and `POST /library/rescan` with filters, sorts, cursors and OpenAPI operations; prove with `http::tests::library_status_route_is_registered`, `http::tests::album_detail_lists_discs_and_tracks`, `http::tests::invisible_track_is_404`, `http::tests::missing_music_scope_is_403`, `http::tests::invalid_sort_is_validation_with_pointer`, `http::tests::tracks_filter_by_file_global_id`, `http::tests::rescan_by_member_is_forbidden`, `http::tests::rescan_retry_reauthorizes_after_manage_revocation`, `http::tests::rescan_rolls_back_enqueue_when_replay_storage_fails`, `http::tests::household_required_for_instance_admin_token`, `http::tests::album_counts_and_genres_are_per_caller`, `library::tests::status_response_includes_latest_visible_index_time`, `library::tests::empty_library_status_has_no_last_index_time`, `index::tests::default_payload_parses_a_new_pending_track`, `index::tests::unreadable_tags_index_as_failed_but_playable`, `index::tests::failed_forced_reparse_preserves_successful_index_time`, `idempotency::tests::transactional_completion_filters_headers_before_persisting`, `idempotency::tests::transactional_completion_rejects_invalid_and_5xx_without_consuming_ticket`, `idempotency::tests::identical_retry_replays_201_with_location_and_replayed_header`, `idempotency::tests::replay_policy_keeps_only_gateway_headers_and_rejects_server_errors`, `idempotency::tests::replay_policy_accepts_valid_non_server_status_boundaries`, `idempotency::tests::replay_policy_rejects_invalid_and_server_statuses`, `idempotency::layer::tests::response_capture_ignores_invalid_first_duplicate_and_keeps_allowed_header`, and `registry::tests::transactional_idempotency_policy_is_additive_for_module_contracts`. The replay unit selectors run in `stube-sdk` and the transactional completion selectors in `stube-gateway`; `http::tests::rescan_retry_reauthorizes_after_manage_revocation` and `http::tests::rescan_rolls_back_enqueue_when_replay_storage_fails` are PostgreSQL integration tests (`cargo test -p stube --test search --features "files music" <test-name>`). Keep `11.2` open while browse-sort behavior remains separately scoped.
- [x] 11.3 Let members find a track by title across pages with the D10 `q` filter (#1836). Prove with `http::tests::track_title_search_pages_only_visible_matches`, regenerate OpenAPI and the Dart client with `make api-client`, run Music tests, `make api-check`, `verify` and required CI.
- [x] 11.4 Expose the six D11 list and get tools for tracks, albums and artists over the same read services. Prove matching selections, denied and revoked reads, and scope denial with `music_parity::browse_library_before_and_after_revocation`, and query-bound paging with `music_parity::resume_title_search_in_another_client`. Run the Music tests, `verify` and required CI.
- [x] 11.5 Ship the read-only part of D15 as the Music bundle with SDK routing, using client-architecture groups 4, 7 and 17. Prove with `music_library_navigation`, `music_file_metadata` and `music_retry_and_revocation` in Chromium and the bundle in `contributions_pass_startup_validation`. Group 26 retains the shared event stream, advanced views and playback integrations.
- [x] 11.6 Host the same bundle in Hub and open a track address in the signed-in household. Prove with `music_track_opens_in_hub`, `music_track_system_link`, `music_track_denied_loads_no_bundle` and `music_track_rejects_another_origin`. Update the guide, run focused checks, `verify` and required CI.

## 12. Library MCP tools and parity

Requires: mcp-host group 5 ("Tool pipeline"); mcp-host group 6 ("Core tools and parity harness"); mcp-host group 11 ("Resources and prompts").

- [ ] 12.1 Contribute the remaining library reads (genres and lyrics), `music_library_status`, `music_rescan_library` and the `music/track|album|artist` resources; prove with parity cases `parity::music_rescan_library`, and `mcp::tests::resource_read_checks_view`.

## 13. Original streaming and artwork delivery

Requires: blob-storage group 6 ("Blob read endpoint and trait read"); api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)").

- [x] 13.1 Add `GET`/`HEAD /tracks/{id}/stream` for originals (single range, `If-Range`, `If-None-Match`, strong ETags, `download`, 416 problem, 503 `source-unavailable`); prove with `stream::tests::full_request_has_length_and_accept_ranges`, `stream::tests::open_range_is_206`, `stream::tests::unsatisfiable_range_is_416_with_content_range`, `stream::tests::if_none_match_is_304`, `stream::tests::multi_range_gets_full_200`, `stream::tests::download_sets_rfc6266_disposition`, `stream::tests::invisible_track_reads_no_bytes`, `stream::tests::streaming_records_no_play`.
- [x] 13.2 Add `GET /artwork/{id}` with size selection, for callers who can view a track that uses the artwork (D6); prove with `artwork_http::tests::size_250_returns_300`, `no_size_and_a_larger_one_return_1200_and_never_the_original`, `an_unchanged_picture_is_304_and_not_read_again`, `artwork_of_invisible_album_is_404`, `artwork_of_a_trashed_album_is_404`, `a_tag_the_caller_kept_does_not_answer_after_access_ended`, `an_artist_picture_needs_a_song_of_the_artist_beside_it`, `a_folder_cover_needs_a_song_of_the_album_in_its_folder`, `an_embedded_cover_goes_to_who_sees_another_copy_of_the_album` and `artwork::tests::metadata_is_stripped`.
- [x] 13.3 Name the picture as `artwork` on albums, artists and the album of a track over REST and MCP (D6); prove with `artwork_http::tests::albums_and_tracks_name_their_cover`, `an_album_names_a_folder_cover_only_to_who_sees_a_song_beside_it`, `an_artist_shows_the_newest_cover_the_caller_may_see`, `an_artist_picture_out_of_reach_leaves_a_cover_the_caller_may_see`, `an_artist_skips_a_folder_cover_the_caller_may_not_see` and the parity test `music_parity::browse_library_before_and_after_revocation`.

## 14. Transcoder

Requires: distribution group 11 ("Server image").

- [ ] 14.1 Implement profiles (D8 table, clamping, decision rule) and `GET /formats` plus `music_list_formats` with parity; prove with `profiles::tests::bitrate_200_clamps_to_192`, `profiles::tests::suitable_mp3_is_served_raw`, `profiles::tests::unknown_format_is_validation`, `parity::music_list_formats`.
- [ ] 14.2 Implement the ffmpeg runner (fixed template, `-protocol_whitelist pipe,fd`, input demuxer pinned from the indexed container, stdin feed or a scratch copy passed only as `fd:3`, Landlock jail on Linux, empty environment, timeout, kill on drop, startup probe and `stube_music_ffmpeg_info`); prove with `ffmpeg::tests::arguments_contain_only_template_and_integers`, `ffmpeg::tests::no_file_protocol_and_pinned_demuxer`, `ffmpeg::tests::unknown_container_is_not_transcoded`, `ffmpeg::it::hls_payload_opens_no_path` (`#[ignore]`, CI with ffmpeg), `ffmpeg::it::landlock_denies_data_dir_read`, `ffmpeg::tests::client_disconnect_kills_process`, `ffmpeg::tests::timeout_kills_process`, `ffmpeg::tests::missing_binary_lists_raw_only`, and the `#[ignore]` integration test `ffmpeg::it::flac_to_opus_128_plays` run in CI where ffmpeg is installed.
- [ ] 14.3 Add Music's line to `deploy/image/runtime-packages.txt`: a pinned `ffmpeg` build with `libmp3lame`, `libopus` and the native `aac` encoder and no non-free components (reconciliation F16); prove with the image-build test `ffmpeg -encoders` listing `libmp3lame`, `libopus` and `aac` inside the built server image, failing before the line exists.

## 15. Transcode cache, limits and live responses

- [ ] 15.1 Implement the scratch cache (keyed per household, part file then rename, tail-follow for concurrent requests, LRU eviction, purge directory) and serve cached entries with ranges; prove with `cache::tests::second_request_is_206_from_cache`, `cache::tests::concurrent_requests_share_one_process`, `cache::tests::households_do_not_share_entries`, `cache::tests::eviction_keeps_under_budget`, `cache::tests::aborted_transcode_leaves_no_part_file`.
- [ ] 15.2 Wire transcoding into the stream route (live 200 with `Accept-Ranges: none`, `offset`, instance and per-account limits with `transcoder-busy`, `transcoding-unavailable`); prove with `stream::tests::live_transcode_ignores_range`, `stream::tests::offset_seeks_transcode`, `stream::tests::third_transcode_is_busy_with_retry_after`, `stream::tests::per_account_limit_spares_other_accounts`, `stream::tests::no_ffmpeg_is_transcoding_unavailable`.

## 16. Playlists over REST

Requires: api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); authorization group 10 ("REST: shares").

- [ ] 16.1 Implement the playlist service and routes (create, get, patch, delete with `If-Match`; append/insert, remove, move, replace; hidden-entry filtering and 409; 10000-entry cap; events and search documents); prove with `playlists::tests::create_sets_owner_and_emits_created`, `playlists::tests::create_retry_replays`, `playlists::tests::reused_key_different_body_is_422`, `playlists::tests::append_invisible_track_is_404`, `playlists::tests::viewer_append_is_403`, `playlists::tests::editor_delete_is_403`, `playlists::tests::hidden_entries_are_filtered_and_renumbered`, `playlists::tests::replace_with_hidden_entries_is_409`, `playlists::tests::stale_if_match_is_412`, `playlists::tests::entry_cap_is_validation`, `playlists::tests::shared_with_household_audience_visible_to_members`.

## 17. Playlist MCP tools and parity

Requires: mcp-host group 9 ("Confirmation of destructive tools"); mcp-host group 10 ("Idempotency over MCP").

- [ ] 17.1 Contribute the playlist tools and `music/playlist` resource (destructive ones with `DeletesData`); prove with parity cases `parity::music_get_playlist`, `parity::music_create_playlist`, `parity::music_set_playlist_entries`, and `mcp::tests::delete_playlist_without_elicitation_is_confirmation_required`.

## 18. Favourites, ratings, plays, now playing and queue over REST

Requires: identity group 27 ("Household, membership and token events").

- [ ] 18.1 Implement annotations (`PUT`/`DELETE /favourites/{object}`, `PUT /ratings/{object}`, `GET /favourites`); prove with `annotations::tests::star_album_lists_with_starred_at`, `annotations::tests::star_retry_keeps_starred_at`, `annotations::tests::star_invisible_track_is_404`, `annotations::tests::favourites_are_private`, `annotations::tests::rating_7_is_validation`.
- [ ] 18.2 Implement plays and now playing (`POST`/`GET`/`DELETE /plays`, `GET /now-playing`, `share_now_playing`); prove with `plays::tests::submission_records_play_with_meta`, `plays::tests::duplicate_played_at_recorded_once`, `plays::tests::future_beyond_5_minutes_is_validation`, `plays::tests::invisible_track_play_is_404`, `plays::tests::history_is_private`, `plays::tests::now_playing_hidden_unless_shared`, `plays::tests::now_playing_shared_requires_track_view`, `plays::tests::clear_retry_replays_204`.
- [ ] 18.3 Implement the saved queue (`GET`/`PUT /queue`) and subscriber `music.membership`; prove with `queue::tests::put_then_get_roundtrip`, `queue::tests::invisible_track_in_queue_is_404`, `queue::tests::read_omits_tracks_that_became_invisible`, `membership::tests::removed_member_data_deleted_and_playlists_transferred`.

## 19. Personal MCP tools and parity

Requires: mcp-host group 6 ("Core tools and parity harness").

- [ ] 19.1 Contribute favourites, ratings, plays, now-playing and queue tools and the parity exemption for play submission, streaming and artwork; prove with parity cases `parity::music_list_favourites`, `parity::music_list_plays`, `parity::music_set_queue`, `parity::music_get_now_playing`, `mcp::tests::clear_plays_declined_is_confirmation_declined`, and the coverage test listing no music tool without a case or exemption.

## 20. Export and purge

Requires: core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)"); core-foundation group 18 ("Module data purge (`stube`)").
Requires: files group 17 ("Export and purge").

- [ ] 20.1 Implement the `Exporter` (M3U8, favourites JSON, ListenBrainz JSONL; account and household scopes); prove with `export::tests::playlist_m3u8_paths_include_space_dir`, `export::tests::household_export_contains_only_requester_listens`, `export::tests::m3u8_names_are_sanitised`, `export::tests::listens_match_listenbrainz_schema`.
- [ ] 20.2 Implement the `PurgeHook` (default table purge plus the household's transcode cache directory); prove with `purge::tests::purge_deletes_rows_and_cache_dir`, `purge::tests::reenable_after_purge_rebuilds_from_backfill`.

## 21. Delegated protocol authentication

Requires: api-gateway group 6 ("stube-gateway: authentication and scopes (scope `server`)"); identity group 15 ("Personal access tokens and app passwords").

- [ ] 21.1 Implement amendment A4 in `stube-identity`: `AppPasswordVerifier::verify_key(secret)` looking an app password up by hash alone, with the same state checks and the `app_password:ip` failure bucket; prove with `tokens::tests::verify_key_returns_same_principal_as_basic`, `tokens::tests::verify_key_unknown_counts_ip_failure`, `tokens::tests::verify_key_suspended_household_is_rejected`.
- [ ] 21.2 Implement amendment A1 in `stube-sdk` and `stube-gateway`: `AuthMethods::Delegated` for protocol routes only, the `ProtocolAuth` service (`ctx.protocol_auth()`) with `authenticate(AppPasswordCredential, scopes)` running the verifier, household binding, module enablement, scope check and principal rate limits, returning the problem the layers would have produced; WIT host import; additive contract change; prove with `gateway::tests::delegated_route_skips_rejecting_layers`, `gateway::tests::delegated_on_rest_route_fails_startup`, `protocol_auth::tests::wrong_password_is_unauthenticated_and_throttled`, `protocol_auth::tests::disabled_module_is_not_found`, `protocol_auth::tests::missing_scope_is_forbidden`, `protocol_auth::tests::same_principal_as_basic_auth`.

## 22. OpenSubsonic mount, envelope and authentication

Requires: music group 21 ("Delegated protocol authentication").

- [ ] 22.1 Implement the protocol routes, parameter merging (query and form body), the XML/JSON/JSONP envelope, error mapping and the not-implemented fallback; prove with `subsonic::tests::ping_json_envelope_fields`, `subsonic::tests::view_suffix_and_xml_namespace`, `subsonic::tests::form_post_equals_get`, `subsonic::tests::unknown_method_is_404_code_0`, `subsonic::tests::invalid_jsonp_callback_is_code_10`, `subsonic::tests::extensions_list_without_auth`.
- [ ] 22.2 Implement authentication through `ProtocolAuth` (apiKey, `u`+`p`, `enc:`, token refusal 41 with `helpUrl`, 43, 44, 40, 10, scope → 50, module disabled → 40); prove with `subsonic_auth::tests::api_key_authenticates`, `subsonic_auth::tests::enc_hex_password_authenticates`, `subsonic_auth::tests::account_password_is_40`, `subsonic_auth::tests::token_auth_is_41_with_help_url`, `subsonic_auth::tests::u_with_api_key_is_43`, `subsonic_auth::tests::revoked_key_is_44`, `subsonic_auth::tests::read_only_key_star_is_50`, `subsonic_auth::tests::throttled_username_is_40`, `subsonic_auth::tests::token_info_returns_username`.

## 23. OpenSubsonic browsing, lists and search

- [ ] 23.1 Implement system and browsing methods (`getLicense`, `getMusicFolders`, `getIndexes`, `getMusicDirectory`, `getGenres`, `getArtists`, `getArtist`, `getAlbum`, `getSong`, info and similar methods, `getTopSongs`, `getUser`) with all supported OpenSubsonic fields; prove with `subsonic_browse::tests::directory_hierarchy_artist_album_song`, `subsonic_browse::tests::compilation_album_fields`, `subsonic_browse::tests::song_has_all_supported_fields_even_when_empty`, `subsonic_browse::tests::invisible_album_is_70`, `subsonic_browse::tests::indexes_ignore_articles`.
- [ ] 23.2 Implement lists and search (`getAlbumList`, `getAlbumList2` for all ten types, `getRandomSongs`, `getSongsByGenre`, `getNowPlaying`, `getStarred`, `getStarred2`, `search2`, `search3`); prove with `subsonic_lists::tests::album_list_matches_rest_order`, `subsonic_lists::tests::by_year_requires_from_and_to`, `subsonic_lists::tests::frequent_uses_callers_plays`, `subsonic_lists::tests::empty_query_search3_pages_all_songs`.

## 24. OpenSubsonic media, annotation, playlists, queue and scanning

- [ ] 24.1 Implement `stream`, `download`, `getCoverArt`, `getLyrics`, `getLyricsBySongId` (format choice, `maxBitRate`, `timeOffset`, `estimateContentLength`, fallback to original when busy or unavailable, XML errors on binary methods); prove with `subsonic_media::tests::stream_range_is_206`, `subsonic_media::tests::transcode_with_time_offset`, `subsonic_media::tests::estimated_length_header`, `subsonic_media::tests::busy_falls_back_to_original`, `subsonic_media::tests::invisible_stream_is_xml_error_70`, `subsonic_media::tests::cover_art_rejects_album_id`, `subsonic_media::tests::synced_lyrics_structured`.
- [ ] 24.2 Implement `star`, `unstar`, `setRating`, `scrobble`, playlist methods, play-queue methods, `getBookmarks`, `getScanStatus`, `startScan`; prove with `subsonic_write::tests::star_then_scrobble_visible_over_rest`, `subsonic_write::tests::scrobble_false_sets_now_playing_only`, `subsonic_write::tests::repeated_star_is_idempotent`, `subsonic_write::tests::song_index_to_remove_skips_hidden_entries`, `subsonic_write::tests::viewer_delete_playlist_is_50`, `subsonic_write::tests::save_play_queue_by_index_matches_rest_queue`, `subsonic_write::tests::start_scan_by_member_is_50`.

## 25. OpenAPI and Dart client

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"); api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)").

- [ ] 25.1 Regenerate the OpenAPI document and the Dart client (`stube_api`) for the music routes, and update affected apps (none consume music yet); prove with the generator's snapshot test failing before regeneration and `dart analyze --fatal-infos` passing after.

## 26. Web UI: bundle and library views

Requires: client-architecture group 4 ("`@stube/sdk`: contract and helpers"); client-architecture group 7 ("`WebBundle` contribution and `stube-web-embed`"); client-architecture group 17 ("Shell implementation of `ModuleContext`"); client-architecture group 22 ("Shared event stream").

- [ ] 26.1 Extend the group 11.5 bundle to the remaining D15 routes and verify hashed serving; prove with `web/src/mount.test.ts` (`mounts and unmounts without leaking listeners`) and `bundle::tests::bundle_served_under_hashed_path`.
- [ ] 26.2 Implement the albums, artists, tracks (virtualised), genres, playlists, favourites and history views and the album, artist, playlist and track pages, with empty, loading, error and not-found states and live updates from client events; prove with `web/src/views/albums.test.ts` (`renders first page without loading all`), `web/src/views/album.test.ts` (`not-found problem shows not-found state`), `web/src/views/empty.test.ts`, `web/src/live.test.ts` (`album.created refetches albums`).

## 27. Web UI: player, queue and mini-player background surface

Requires: client-architecture group 24 ("Drag and drop and Send to"); client-architecture group 25 ("Background surfaces and mini-player host"); client-architecture group 26 ("Compact mode"); mobile-apps group 24 ("stube_module: webview host, handoff and bridge (scope `sdk`)").

- [ ] 27.1 Implement the player engine (single audio element, format choice, `offset` seeking for transcodes, error handling with retry and skip, play submission rule, Media Session, `BroadcastChannel` tab exclusivity); prove with `web/src/player/format.test.ts` (`flac unsupported picks first supported transcode`), `web/src/player/errors.test.ts` (`busy retries after Retry-After`, `not-found skips with toast`), `web/src/player/plays.test.ts` (`one-minute skip of five-minute track submits no play`), `web/src/player/tabs.test.ts` (`second tab start pauses first`).
- [ ] 27.2 Implement the queue (operations, debounced save, restore without autoplay) and the `player` background surface, declared with `autostart` in its `BackgroundDecl` so a restored queue shows the mini-player without opening a window (reconciliation F22), with the mini-player (desktop host and phone dock), drag-and-drop targets and keyboard/ARIA behaviour; prove with `web/src/queue.test.ts` (`restore after reload is paused at saved position`), `web/src/miniplayer.test.ts` (`keeps playing when all windows unmount`, `household switch stops playback`, `space toggles playback`), `web/src/dnd.test.ts` (`album drop appends tracks`, `photo drop is refused with hint`).

## 28. Skill update and verification

- [ ] 28.1 Update `.claude/skills/stube-module/SKILL.md`: `scratch` as a provided capability (`ctx.scratch()`), the delegated protocol-authentication pattern for compatibility protocols, and Music as a worked example for event-derived libraries; verify by reading the skill against design D2, D9 and D16.
- [ ] 28.2 Run `make check` and the project `verify` skill against a server with Music enabled: upload an audio file through Files, list it under `/api/music/v1/tracks`, stream it with a range request, and call `/dav/music/rest/ping` with an app password.

## 28b. Folder paths that are out of date (files 38.1b)

- [x] 28b.1 Take a repeated place for its whole folder without reading a file, and keep an album that is known by its folder; prove with `ingest::tests::a_repeated_place_moves_its_folder_without_reading_a_file`, `a_repeated_place_takes_no_change_from_the_event_that_brings_it`, `a_repeated_place_that_is_known_leaves_the_rest_of_the_folder`, `assemble::tests::albums_whose_folders_swap_names_get_their_covers_again`, `an_album_with_a_live_track_outlasts_one_with_only_trashed_tracks`, `assemble::tests::an_album_known_by_its_folder_keeps_its_id_when_the_folder_moves` and `files_folder_moves::music_passes_over_an_old_event`.

## 29. Files from an upload link

- [x] 29.1 Store `link_id` on tracks and folder images from `written_by` in Files' events (`files` D10, migration 0005) and let a picture from an upload link count only for albums and artists of that link (D6); prove with `ingest::tests::tracks_and_folder_images_keep_the_link_they_came_through`, `artwork::tests::a_folder_cover_from_a_link_counts_only_for_tracks_of_that_link`, `artwork::tests::an_embedded_cover_from_a_link_counts_only_for_an_album_of_that_link`, `artwork::tests::an_artist_picture_from_a_link_counts_only_for_an_artist_of_that_link`, `artwork::tests::a_newer_album_from_a_link_does_not_give_the_households_artist_its_picture`, `artwork::tests::pictures_stay_while_a_track_waits_to_be_read_again`, `assemble::tests::a_track_with_new_content_stays_in_its_album_until_it_is_read`, `ingest::tests::new_content_keeps_the_tags_of_the_same_origin_only`, `ingest::tests::trash_and_restore_each_refresh_the_albums`, and over WebDAV and a real upload link with `music_link_uploads::files_from_an_upload_link_change_only_the_albums_they_came_with`.
- [x] 29.2 Let a track from an upload link join an album without changing what the album and its artists show (D6); prove with `assemble::tests::a_track_from_a_link_joins_the_households_album_and_changes_nothing_else`, `assemble::tests::the_household_decides_an_album_a_guest_had_first`, `assemble::tests::an_album_from_a_link_does_not_rename_the_households_artist`, `assemble::tests::tracks_through_one_link_decide_their_own_album`, `assemble::tests::tracks_with_an_unknown_writer_all_decide`, `assemble::tests::the_household_still_decides_while_its_track_waits_to_be_read_again`, `assemble::tests::a_refresh_that_changes_nothing_publishes_nothing`, `assemble::tests::an_artists_new_name_updates_each_of_their_albums_once`, `http::tests::a_genre_counts_the_albums_that_show_it`, `http::tests::a_track_from_a_link_names_no_disc_of_the_households_album`, and the same end-to-end test as 29.1.

## 30. Restored tracks in search

- [x] 30.1 Publish `track.trashed` instead of `track.deleted` when a file goes to the trash, and `track.deleted` when it is deleted for good, trashed or not (D5); prove with `ingest::tests::trash_hides_track_keeps_annotations_and_entries`, `ingest::tests::restore_brings_back_same_id_and_stars`, `ingest::tests::delete_at_the_known_version_removes_the_track`, and with the step `a_restored_song_is_found_again` of `music_link_uploads::files_from_an_upload_link_change_only_the_albums_they_came_with`.

## 31. Files that changed while Music was off

Requires: files group 45 ("Whether an object still exists").

- [x] 31.1 Ask Files about the file of every track and folder image after Music was off (D5, migration 0006); prove with `catch_up::tests::only_a_file_that_is_gone_deletes_its_track`, `a_track_files_cannot_answer_for_is_kept`, `a_track_that_fails_does_not_hold_up_the_others`, `a_trashed_file_hides_its_track_and_deletes_nothing`, `a_picture_that_is_no_cover_stays_hidden_while_its_file_exists` and `what_a_run_hid_shows_again_when_its_file_was_restored_meanwhile`, and with the owner and another member in the step `music_catches_up_with_files_changed_while_it_was_off` of `music_link_uploads::files_from_an_upload_link_change_only_the_albums_they_came_with`.

## 32. Songs in mounted folders

Requires: files group 46 ("Mounted files in Photos and Music").

- [x] 32.1 Read mounted songs from the rows in one job per household, behind uploads (D5, migration 0007); prove with `mounted::tests::songs_that_failed_before_are_read`, `a_disk_that_was_away_leaves_no_song_failed`, `an_absent_disk_does_not_keep_another_from_being_read`, `a_switch_off_in_the_middle_of_a_song_leaves_nothing_half_read`, `a_run_ends_after_its_share_and_queues_itself`, `a_song_that_cannot_be_read_fails_after_five_tries`, `a_song_that_takes_the_server_down_is_left_alone_in_the_end`, `a_rescan_reads_mounted_songs_in_their_own_run`, `ingest::tests::an_uploaded_song_is_indexed_while_mounted_songs_wait`, `a_moved_mounted_song_queues_no_job_and_refreshes_its_album`, `a_detached_folder_leaves_no_song` and `artwork::tests::a_mounted_album_is_left_as_it_is`.
- [x] 32.2 Show who manages the household how many mounted songs are read; prove with `mounted::tests::a_member_whose_access_ended_sees_no_mounted_song` and the web test `tells who manages the household how far Music is with mounted folders`.
- [ ] 32.3 Take the cover of a mounted album while its songs are read, without reading them again at each refresh.
- [x] 32.4 Start a run when a mount is switched on or a scan finishes, from `dev.stube.files.mount.updated`; prove with `mounted::tests::a_mount_that_is_switched_on_starts_a_run_in_its_household_only`, `a_mount_that_a_scan_found_again_starts_a_run`, `a_mount_that_cannot_be_read_starts_no_run` and `stube-files` `tests/mounts.rs::a_switch_that_changes_is_announced_once`.

## 33. Web UI: covers

- [x] 33.1 Show the covers of albums, artists, tracks and the playing track, on the web and in Hub, and load further pages while somebody scrolls (D6); prove with the web tests `albums show as tiles with their cover or a placeholder`, `an album tile opens the menu once, by mouse, touch and keyboard`, `artists and tracks show a small cover`, `an album and its player show the cover`, `3,000 albums load while somebody scrolls, and no sooner`, `the next page comes also when a busy browser reports late`, `a next page that fails keeps the albums and waits for a click`, `coming back keeps the albums and the place until the answer` and the Hub test `shows the covers of albums inside Hub, and of the album that plays`.
- [x] 33.2 Keep the place in the albums, artists and tracks when somebody comes back from one; prove with the web tests `back to the albums keeps the place`, `back to the artists keeps the place`, `back to the tracks keeps the place` and `another search for tracks starts at the top`.

## 34. A cover for each copy of an album

- [x] 34.1 Store the best cover of each folder of an album, and fill the rows after an update (D6, migration 0008), without a change to what anybody sees; prove with `covers::tests::each_folder_of_an_album_keeps_its_best_cover`, `the_same_picture_in_two_folders_is_stored_once`, `an_album_with_a_picture_in_a_song_keeps_no_folder_cover`, `an_image_from_a_link_counts_in_no_folder_of_the_household`, `a_replaced_image_leaves_nothing_of_the_old_one`, `a_folder_that_cannot_be_read_now_keeps_its_cover`, `the_check_asks_once_after_the_update_and_then_no_more` and `an_album_whose_song_cannot_be_read_does_not_keep_the_check_asking`.
- [x] 34.2 Give each person the best cover they may see (D6); prove with `artwork_http::tests::each_person_gets_the_cover_beside_their_own_copy`, `the_same_picture_beside_two_copies_goes_to_both_people`, `a_picture_in_a_song_goes_before_a_cover_beside_ones_own_copy`, `a_cover_goes_when_access_to_the_copy_beside_it_ends`, `a_cover_moves_with_its_folder_and_not_without_the_songs`, `the_next_best_image_follows_one_that_goes` and `an_album_the_job_has_not_seen_shows_what_it_showed_before`.

## 35. A player of its own

- [x] 35.1 Replace the browser's media controls in the Music window with the module's own, name a disc only when there are several, and open the window as wide as the others; prove with the web tests `music_play_and_pause_are_one_button_that_says_which`, `music_position_is_set_by_keyboard_and_shown_as_time`, `music_volume_is_offered_where_there_is_room_for_it` and `music_names_a_disc_only_when_there_is_more_than_one`.
- [x] 35.2 Put the wide player in one band, give it a mute button, mark the row of the track it holds and say that a track is loading; prove with the web tests `music_wide_player_is_one_band`, `music_speaker_button_mutes_and_unmutes`, `music_marks_the_row_that_plays_and_its_button_pauses_it`, `music_says_that_a_track_is_still_loading` and `music_space_does_only_what_the_focused_control_does`.
- [x] 35.3 Show a track that failed as stopped and load it again from either play button; prove with the web tests `music_loads_a_failed_track_again_from_the_row_button` and `music_shows_a_track_that_broke_as_stopped_and_loads_it_from_the_row_button`, each also for the player's button.
