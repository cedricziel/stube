# Tasks

Each group is one PR (under ~500 changed lines). Within a task, write the named test first and watch it fail. Groups 1 to 7 build the worker and need only the repository's tooling. Groups 8 to 21 live in the `stube-photos` crate and cite the photos change with `Requires:` lines. Group 24 builds the worker's container image (distribution cites it), group 25 amends search-and-activity (reconciliation F18). Commit scopes: `ml` for groups 1 to 7 and 24, `photos` for 8 to 21, `core` for 25.

**First release (design D0): find photos by what they show, without faces.** Its tasks, in the order of their PRs, each stacked on the one before:

1. 25.1, 25.2
2. 24.1 to 24.6
3. 8.1a, 8.2, 9.1, 9.3
4. 10.0, 10.1, 10.3, 10.4, 12.1a, 19.3a
5. 10.2, 10.5, 10.6, 19.5
6. 25.5
7. 9.2, 12.1b, 12.4
8. 20.1a, 20.5
9. 20.6, 22.3a, 22.3b, 23.1a

Nothing is visible to a person before step 7, and steps 3 to 6 do nothing on a server without a worker. The other open tasks belong to faces (#2666) or to changing the model.

## 1. Model catalog and wire types (`stube-ml-proto`)

- [x] 1.1 Create `server/crates/stube-ml-proto` with `[package.metadata.stube] kind = "helper"`, and extend `scripts/check-architecture.py` so a `bin` crate named `stube-ml*` may depend on `helper` crates only; prove with failing test `scripts/tests/test_check_architecture.py::test_ml_bin_may_depend_on_helpers_only`
- [x] 1.2 Add catalog types (`ModelKey` `<id>@<version>`, `Task`, `CatalogEntry` with dimension, input, thresholds, licence, memory estimate, profiles, files) and the embedded `models.lock` parser; prove with failing tests `catalog::tests::parses_embedded_lock`, `catalog::tests::model_key_rejects_missing_version`
- [x] 1.3 Add the licence and pinning gate: allow-listed SPDX ids only, non-empty SHA-256 and size, URLs with an immutable revision, every `face` model has an HNSW index name; prove with failing tests `catalog::tests::rejects_noncommercial_licence`, `catalog::tests::rejects_unpinned_url`, `catalog::tests::face_model_needs_index_name`
- [x] 1.4 Add serde wire types for every worker route (D3) and the problem slugs; prove with failing test `wire::tests::round_trips_every_route_fixture` (JSON fixtures under `tests/fixtures/wire/`)
- [x] 1.5 Add `MlClient` (base URL, bearer token, timeout, no redirects, multipart upload, problem mapping to `MlError`); prove with failing tests `client::tests::maps_overloaded_with_retry_after`, `client::tests::refuses_redirect`, `client::tests::never_sends_token_to_other_host`

## 2. Worker skeleton: configuration, token, health and metrics (`stube-ml`)

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)").

- [x] 2.1 Create `server/crates/stube-ml` (`kind = "bin"`) with subcommands `serve`, `fetch-models`, `healthcheck`, `bench` and configuration from `stube-ml.toml` and `STUBE_ML_*` (D4 table); prove with failing tests `config::tests::env_overrides_file`, `config::tests::threads_default_is_half_the_cores_capped_at_four`, `config::tests::non_cpu_device_refused`
- [x] 2.2 Read and check the token file (≥ 32 bytes, mode `0600`, one trailing newline stripped), constant-time bearer check; prove with failing tests `auth::tests::short_token_file_refused`, `auth::tests::group_readable_token_file_refused`, `tests/http.rs::missing_token_is_401_problem`, `tests/http.rs::wrong_token_is_401_problem`
- [x] 2.3 Add `/healthz`, `/readyz` (models-missing, models-loading, checksum-mismatch), `/v1/info` (API version, file digests) and `/v1/models` with states, and the `healthcheck` command probing `/readyz` without a shell; prove with failing tests `tests/http.rs::ready_is_503_when_configured_model_missing`, `tests/http.rs::ready_is_503_while_loading`, `tests/http.rs::health_needs_no_token`, `tests/http.rs::info_lists_file_digests`, `tests/http.rs::info_needs_token`, `tests/healthcheck.rs::exits_nonzero_when_not_ready_within_three_seconds`
- [x] 2.4 Add `/metrics` (OpenMetrics) with the metric families of the spec and a content-free logging filter; prove with failing tests `tests/http.rs::metrics_count_requests_by_outcome` and `logging::tests::request_text_never_logged`
- [x] 2.5 Bind to loopback by default and expose no outbound client in `serve`; prove with failing test `tests/no_egress.rs::serve_makes_no_outbound_connection` (runs the server in a test network namespace when available, else asserts the `serve` code path holds no `reqwest` client via a compile-time feature split)
- [x] 2.6 Reserve the module id `ml-worker` in the registry's reserved ids, so the problem namespace `urn:stube:problem:ml-worker:` cannot be claimed by a module (core-foundation amendment, reconciliation F26); prove with failing test `registry::tests::ml_worker_id_is_reserved`
- [x] 2.7 Give `threads` to every ONNX Runtime session (text, picture and both face sessions, at start and when opened again), which nothing did although the setting was read and checked; prove with failing test `tests/threads.rs::every_session_computes_with_the_configured_threads`

## 3. Model fetch and verification (`stube-ml`)

- [x] 3.1 Export and publish the production models with `tools/ml-export/` (pinned versions, opset 17, INT8 text towers), upload them to the `models-2027.1` release, and record URLs, sizes and SHA-256 in `models.lock`; prove with failing test `catalog::tests::production_models_have_published_sizes_and_digests` and `catalog::tests::rejects_unpinned_url` passing on the real lock
- [x] 3.2 Implement `stube-ml fetch-models` (streamed hashing into `.partial`, fsync, rename, resume by range, licence files, `installed.json`); prove with failing tests `fetch::tests::truncated_download_leaves_no_final_file`, `fetch::tests::hash_mismatch_names_file`, `fetch::tests::verified_files_are_skipped_without_network`, `fetch::tests::earlier_verified_models_survive_a_failure` (against a local test HTTP server)
- [x] 3.3 Verify every configured file at `serve` startup per model; prove with failing tests `tests/models.rs::tampered_file_marks_model_checksum_mismatch`, `tests/models.rs::other_models_still_serve_when_one_is_bad`
- [x] 3.4 Refuse `test-tiny-*` models unless `--allow-test-models`; prove with failing test `tests/models.rs::test_models_refused_by_default`
- [x] 3.5 Re-export the production image-text models with the pinned Transformers 5.10.1 toolchain at opset 18, adapt the SigLIP2 wrapper to its pooled-feature output while preserving worker preprocessing, publish the updated assets and update their production lock entries; prove with failing tests `test_export_uses_opset_18_and_int8_text_towers`, `test_requirements_match_exporter_version_pins`, and `catalog::tests::production_models_have_published_sizes_and_digests`, plus the real export's ONNX Runtime/reference numerical checks

## 4. Image and text embedding inference (`stube-ml`)

- [x] 4.1 Generate and commit the tiny test models with `tools/ml-export/tiny.py` and a test catalog; prove with failing test `tests/models.rs::tiny_models_load_and_verify`
- [x] 4.2 Decode images with limits (32 MiB, 50 MP from the header, EXIF orientation) and per-model preprocessing (resize, centre crop, normalisation constants from the catalog); prove with failing tests `preprocess::tests::bomb_rejected_before_decode`, `preprocess::tests::exif_orientation_applied`, `preprocess::tests::clip_normalisation_matches_reference_tensor`
- [x] 4.3 Run image towers through ONNX Runtime sessions and return L2-normalised embeddings with per-image errors; prove with failing tests `tests/http.rs::image_batch_returns_one_result_per_image`, `tests/http.rs::corrupt_image_fails_alone`, `tests/http.rs::unknown_model_is_404_problem`, `tests/http.rs::too_many_images_is_413`
- [x] 4.4 Tokenise with `tokenizers` from `tokenizer.json`, truncate to the context length, run text towers; prove with failing tests `tests/http.rs::text_embeddings_share_space_with_images` (tiny model fixture with a known nearest image), `tests/http.rs::empty_text_is_400_with_pointer`

## 5. Face detection and face embeddings (`stube-ml`)

- [x] 5.1 Run YuNet on a 640 px longest-edge input, decode boxes and landmarks, apply `min_score` and `min_size_px`, normalise to [0, 1]; prove with failing tests `faces::tests::two_people_fixture_yields_two_boxes` (committed YuNet), `faces::tests::mountain_fixture_yields_none`
- [x] 5.2 Align faces on five landmarks to 112 × 112 (similarity transform), compute the quality score, run the recogniser and normalise; prove with failing tests `faces::tests::alignment_matches_reference_crop`, `faces::tests::blurred_face_has_lower_quality`
- [x] 5.3 Serve `/v1/faces`; prove with failing tests `tests/http.rs::faces_response_has_box_landmarks_and_embedding`, `tests/http.rs::face_model_required_for_faces_route`

## 6. Batching, backpressure and memory limits (`stube-ml`)

- [x] 6.1 Add per-model `BatchQueue` (`max_batch`, `batch_wait`, separate text queue) and split results back to requests; prove with failing test `batch::tests::four_concurrent_requests_share_one_inference`
- [x] 6.2 Add `max_queue` backpressure with 503 `overloaded` and `Retry-After`; prove with failing test `tests/http.rs::full_queue_is_503_with_retry_after`
- [x] 6.3 Add memory accounting from catalog estimates, LRU unload, `idle_unload` and `keep_text_warm`; prove with failing tests `memory::tests::load_over_limit_is_refused_with_memory_limit`, `memory::tests::idle_unload_keeps_text_tower`

## 7. Golden vectors, thresholds and worker benchmark (`stube-ml`, `ci`)

- [x] 7.1 Add the public-domain and CC0 fixture images with `fixtures/README.md` (source pages, licences) and generate golden vectors for the default model with `tools/ml-export/reference.py`; prove with failing test `tests/golden.rs::golden_vectors_match` (ignored unless `STUBE_ML_MODELS_DIR` is set)
- [x] 7.2 Add CI job `ml-models` (on changes to `server/crates/stube-ml*` or `Cargo.lock`, and weekly) that fetches the pinned models, checks their SHA-256 and runs the golden and retrieval tests; actions pinned to full SHAs; prove by a run that fails on a deliberately altered golden vector
- [ ] 7.3 Calibrate `assign_distance`, `cluster_distance`, `min_quality` and the photos space `max_distance` on the fixtures and record them in `models.lock`; prove with failing tests `tests/golden.rs::same_person_pairs_below_assign_distance` and `tests/golden.rs::different_people_above_cluster_distance`
- [ ] 7.4 Add `stube-ml bench` (throughput per route and model, p95 text latency, RSS) printing a JSON report; prove with failing test `bench::tests::report_contains_every_configured_model`

## 8. Schema and configuration in photos (`photos`)

Requires: photos group 1 ("Crate scaffold, manifest and configuration"); photos group 2 ("Asset schema and authorization types"); core-foundation group 7 ("`stube-db`: pool and migration runner"); search-and-activity group 1 ("Search contracts in stube-sdk").

- [x] 8.1a Add the tables `ml_household_state`, `ml_asset_state` and `ml_asset_embeddings` in the form design D7 gives for the first release, as Photos' next free migration, schema only; prove by adding them to the failing test `migrations::tests::photos_tables_enforce_tenant_rls`, which checks the startup invariants and that another household's rows are invisible, with `migrations::tests::a_deleted_photo_takes_all_that_was_read_along`, `migrations::tests::a_photo_that_does_not_exist_gets_no_vector_and_no_face` and `migrations::tests::photos_needs_no_pgvector_on_its_path`, and to `stube/tests/purge_modules.rs::default_purge_empties_every_shipped_module_for_one_household`
- [x] 8.1b Add the columns and tables for faces in the form design D7 gives for migration 0022; prove with the tests of 8.1a over the new tables, `migrations::tests::a_deleted_photo_takes_all_that_was_read_along`, `migrations::tests::a_photo_that_does_not_exist_gets_no_vector_and_no_face`, `migrations::tests::a_person_cannot_go_while_a_face_names_them`, `migrations::tests::a_face_is_assigned_only_with_a_person`, `migrations::tests::a_face_cannot_name_another_households_person`, `migrations::tests::faces_arrive_beside_what_was_read_before` and `migrations::tests::faces_are_off_until_somebody_turns_them_on`
- [x] 8.2 Add the `[modules.photos]` keys `ml_url`, `ml_token` (in `secret_keys`), `ml_timeout` and `clip_model`, with no worker configured as the default; prove with failing tests `config::tests::no_worker_is_the_default`, `config::tests::empty_url_is_no_worker`, `config::tests::token_required_with_a_url`, `config::tests::unknown_clip_model_names_key`, `config::tests::the_token_is_never_printed`, `config::tests::a_worker_address_is_a_plain_http_url`, `stube/tests/lifecycle.rs::photos_reads_the_worker_token_from_its_file`

## 9. ML client, fake worker and query embedder (`photos`)

Requires: photos group 14 ("Intelligence hook and face settings"); search-and-activity group 7 ("Semantic search and fusion").

- [x] 9.1 Make `MlClient` from the configuration (`ml::Worker`) and add the `FakeWorker` test harness (`stube-ml-proto` feature `testing`, fixture tags); prove with failing test `ml::tests::fake_worker_embeds_tagged_fixture_deterministically` and `ml::tests::no_address_or_no_model_is_no_worker`
- [x] 9.2 Contribute the `QueryEmbedder` for the active space (gives up after 1.9 s, no waiting for 5 s after a timeout and 30 s after another failure, error code `ml-unavailable`, no logging of the text, not even when the worker echoes it in an error body, because the core logs the embedder's error), none without a worker or with `clip_model = "none"`; prove with failing tests `stube/tests/photos_reading.rs::embedder_registered_for_active_space`, `::no_embedder_without_a_worker`, `reading::query::tests::a_worker_that_is_too_slow_is_asked_again_after_five_seconds`, `::a_worker_that_fails_is_asked_again_after_thirty_seconds`, `::a_refused_text_does_not_stop_other_searches`, `::a_long_text_is_cut_to_what_the_worker_takes`, `::an_error_that_echoes_the_search_text_does_not_carry_it`, and through the server `stube/tests/photos_search_text.rs::search_text_is_not_logged`
- [x] 9.3 Add the model check against `/v1/info` (API version, key and SHA-256) and `/readyz` with worker state `ready|degraded|unreachable` cached for 30 s; prove with failing test `ml::tests::other_model_version_is_degraded`, `ml::tests::the_order_of_the_files_does_not_matter`, `ml::tests::a_worker_set_to_the_model_twice_is_ready`, `ml::tests::a_worker_that_answers_but_cannot_work_is_degraded`, `ml::tests::the_state_is_looked_up_again_after_30_seconds`, `ml::tests::callers_at_the_same_time_share_one_look`, `ml::tests::a_silent_worker_is_unreachable_after_two_seconds`
- [ ] 9.4 For faces: add the key `face_model` (without the test models), let `ml::Worker` serve without a `clip_model`, and extend `contribute` with the person type, routes and tools; prove with failing tests `config::tests::unknown_face_model_names_key`, `ml::tests::faces_alone_are_a_worker` and `intelligence::tests::person_type_only_with_faces`

## 10. Asset state, reconcile and the processing job (`photos`)

Requires: photos group 7 ("Sandboxed decoding and derivatives"); photos group 14 ("Intelligence hook and face settings"); jobs-and-events group 1 ("Contracts in stube-sdk"); jobs-and-events group 6 ("Recurring jobs").

- [x] 10.0 Add the household setting `semantic_search` (default `true`) and `Wants::embedding` (photos 14.3), and `Search::refresh` to `stube-sdk` with the next minor of the module contract (D1); prove with failing tests `settings::tests::semantic_search_default_on`, in `stube-search` `index::tests::refresh_replaces_an_equal_revision`, `index::tests::refresh_keeps_a_newer_revision` and `index::tests::refresh_does_not_bring_back_a_removed_document`
- [x] 10.1 Register the implementation in the server, implement `preview_ready(tx, asset, wants)` upserting `ml_asset_state` as due per `Wants` in Photos' derive transaction, and recurring `photos.ml-kick` enqueueing `photos.ml-process` when due rows exist; prove with failing tests `reading::tests::kick_enqueues_process_for_due_rows`, `reading::tests::preview_ready_creates_state_row`, `reading::tests::same_revision_does_not_requeue`, `reading::tests::semantic_search_off_queues_no_embedding`, `reading::tests::without_a_worker_photos_wait_and_nothing_is_queued`
- [x] 10.2 Let `photos.ml-kick` add the existing library (newest first, 1,000 per transaction), make `preview-missing` rows of ready photos due again and set `library_read_at` when the first reading is complete; prove with failing tests `reading::tests::existing_library_is_backfilled`, `reading::tests::the_library_is_added_a_page_at_a_time_newest_first`, `reading::tests::reading_goes_on_after_a_restart`, `reading::tests::photo_trashed_while_due_is_processed_after_restore`, `reading::tests::a_preview_that_storage_lost_counts_as_a_failure`, `reading::tests::unreadable_photo_does_not_keep_the_first_reading_open`, `reading::tests::later_photos_do_not_reopen_the_first_reading`, `reading::tests::a_photo_the_first_pass_missed_is_added`
- [x] 10.3 Add `photos.ml-process` claim, inference, write and yield loop (D9 steps 3 to 6, previews through `PhotosStore::preview`, at most 4 and 64 MiB, no transaction open during the call) on queue `ml` with concurrency 1 and priority -1; prove with failing tests `reading::tests::uploaded_photo_gets_embedding`, `reading::tests::revision_change_during_inference_is_not_overwritten`, `reading::tests::a_photo_deleted_during_inference_does_not_stop_the_others`, `reading::tests::job_yields_after_time_budget`, `reading::tests::no_transaction_is_open_while_the_worker_computes`, `reading::tests::a_batch_reads_at_most_64_mib`, `reading::tests::results_are_dropped_when_the_search_was_switched_off_meanwhile`, `reading::tests::a_photo_somebody_is_changing_does_not_stop_the_others`, `reading::tests::a_vector_of_another_dimension_is_not_stored`, and in `stube-jobs` `config::tests::ml_queue_runs_one_job`
- [x] 10.4 Map worker failures to outcomes and per-asset failures with backoff and the 5-failure cut-off; prove with failing tests `reading::tests::worker_down_retries_without_failing_assets`, `reading::tests::fifth_invalid_image_marks_failed`, `reading::tests::a_worker_without_the_model_is_asked_again_later`. A disabled module's jobs wait in the job system itself (`stube-jobs` `claim.rs::jobs_of_disabled_module_stay_pending_and_run_after_reenable`)
- [x] 10.5 Give way to previews and rest after library batches (D9 steps 2 and 6); prove with failing tests `reading::tests::no_batch_while_previews_are_made`, `reading::tests::a_long_backup_goes_first_though_its_photos_waited_for_an_hour`, `reading::tests::a_stuck_preview_does_not_stop_the_reading`, `reading::tests::a_photo_in_the_trash_does_not_stop_the_reading`, `reading::tests::nothing_is_asked_after_the_search_was_switched_off`, `reading::tests::new_photos_are_read_before_the_library`, `reading::tests::library_batches_rest_as_long_as_they_took`, `reading::tests::the_next_job_waits_for_the_rest_that_does_not_fit_in_this_one`
- [x] 10.6 Ask for the photos of a batch one at a time when the worker broke at it, and count a failure for one that breaks it alone (D9); prove with failing tests `reading::tests::a_photo_that_breaks_the_worker_does_not_stop_the_others`, `reading::tests::a_photo_that_ends_the_worker_is_blamed_once_it_is_back`, `reading::tests::a_worker_that_stays_away_blames_no_photo_and_keeps_what_was_read`, `reading::tests::a_worker_that_fails_at_every_picture_blames_none` `ml::tests::a_worker_works_when_it_reads_a_picture` and `ml::tests::a_worker_that_calls_a_good_picture_invalid_does_not_work`

## 11. Model changes and reprocessing (`photos`)

Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); authorization group 5 ("Consistency, cache, batch and access").

- [ ] 11.1 Reconcile detects a changed `clip_model` or `face_model`, flags rows in batches of 5,000, and step 4 deletes other models' embeddings; prove with failing tests `tests/ml_models.rs::switching_clip_model_reembeds_everything`, `tests/ml_models.rs::old_embedding_kept_until_replaced`
- [ ] 11.2 Add `POST /api/photos/v1/intelligence/reprocess` (household `manage`, `core:admin`, `Replay`); prove with failing tests `tests/ml_api.rs::reprocess_failed_retries_failed_assets`, `tests/ml_api.rs::reprocess_denied_for_member`, `tests/ml_api.rs::reprocess_retry_replays_same_job`, `tests/ml_api.rs::reprocess_faces_while_off_is_409`, `tests/ml_api.rs::reprocess_invalid_target_points_at_target`

## 12. Search documents, person search source and refresh (`photos`)

Requires: photos group 16 ("Search source, facade and status"); search-and-activity group 4 ("Index submission and drain").

- [x] 12.1a Declare the space of each readable model on Photos' search source, keep its `max_distance` in `models.lock`, and add the vector of the active model to every submission of a photo's document while the search is on (D10); submit it through `Search::refresh` when a photo was read, so the photo keeps its revision. This belongs to step 4: a photo read before would need a second submission later. Prove with failing tests `reading::tests::a_read_photo_is_queued_for_search_with_its_vector_at_its_revision`, `search::tests::every_submission_carries_the_vector_while_the_search_by_content_is_on`, `reading::tests::a_photo_the_index_cannot_take_is_read_again`, and through the real server `stube` `tests/photos_reading.rs::an_uploaded_photo_is_in_the_search_index_with_its_vector`, which also runs against a real worker
- [x] 12.1b Prove that a search finds what the vectors say; failing tests `tests/ml_search.rs::description_finds_photo_without_matching_text` (FakeWorker), `tests/ml_search.rs::unrelated_words_find_no_photo`
- [ ] 12.2 For faces: add `ml_asset_refresh` and job `photos.asset-refresh` (200 per transaction through `PhotosStore::sidecars_changed`); prove with failing test `tests/ml_search.rs::rename_marks_sidecars_changed`
- [ ] 12.3 Add the `photos/person` `SearchSource` and `DocumentSource` for named, visible persons; prove with failing tests `tests/ml_search.rs::named_person_is_searchable`, `tests/ml_search.rs::documents_carry_no_people` (the document of a photo names nobody on it), `tests/ml_search.rs::guest_gets_no_person_hit`
- [x] 12.4 Prove who finds a private photo by what it shows, each over `GET /api/v1/search` and `core_search`, which must return the same photos, counts and cursor, with the real permission engine; failing tests `tests/ml_search.rs::description_finds_photo_without_matching_text` (the owner), `::member_and_guest_without_access_find_nothing` (also an admin), `::ended_share_finds_nothing`, `::other_household_finds_nothing`, `::non_member_is_refused_before_the_worker_is_asked`

## 13. Face detection writes, suppressions, model carry-over and XMP regions (`photos`)

Requires: photos group 6 ("Extraction job, sidecar pairing and Live Photos"); photos group 8 ("Stube XMP sidecar writes").

- [ ] 13.1 Write faces in step 4 with score, size and suppression filters, and the opt-out race check on `ml_household_state`; prove with failing tests `tests/ml_faces.rs::two_faces_stored_for_two_people`, `tests/ml_faces.rs::suppressed_box_is_discarded`, `tests/ml_faces.rs::results_after_opt_out_are_discarded`
- [ ] 13.2 Match new detections to old faces by IoU (Hungarian) on revision changes (in the best of four quarter turns, D11) and face model changes, carrying person, assignment and rejections; prove with failing tests `tests/ml_faces.rs::rotation_keeps_person`, `tests/ml_faces.rs::a_deleted_person_stays_away_after_a_turn`, `tests/ml_faces.rs::a_turn_does_not_suppress_another_persons_face`, `tests/ml_faces.rs::face_model_switch_keeps_named_persons`
- [ ] 13.3 Implement `PhotoIntelligence::imported_regions` (add the table `ml_imported_regions` and replace the asset's rows) and assign detected faces overlapping an imported region `manual` to the named person, creating it if needed; prove with failing tests `tests/ml_regions.rs::imported_name_becomes_person`, `tests/ml_regions.rs::regions_kept_while_faces_off`, `tests/ml_regions.rs::reimport_replaces_regions`
- [ ] 13.4 Implement `PhotoIntelligence::named_regions` (boxes and names of faces of named persons); prove with failing tests `tests/ml_regions.rs::named_regions_follow_rename`, `tests/ml_regions.rs::unnamed_faces_not_exported`

## 14. Incremental clustering (`photos`)

- [ ] 14.1 Add the exact neighbour search in pages (D8, same model only), and remove `index_name` from the model catalog, which nothing uses; prove with failing tests `cluster::tests::pages_find_the_same_neighbours_as_one_pass`, `cluster::tests::other_model_faces_ignored`
- [ ] 14.2 Add assignment (step 1) respecting manual faces and rejections, including hidden persons, for new faces and for older ones near a newly assigned face (D13); prove with failing tests `cluster::tests::new_face_joins_known_person`, `cluster::tests::rejected_person_never_assigned`, `cluster::tests::manual_assignment_untouched`, `cluster::tests::a_stranger_is_not_compared_with_everybody_again`, `cluster::tests::a_waiting_face_joins_when_a_second_neighbour_arrives`
- [ ] 14.3 Add seeding (step 2, DBSCAN on pending faces above `min_quality`) creating persons with events; prove with failing tests `cluster::tests::five_faces_form_new_person`, `cluster::tests::single_face_stays_pending`, `cluster::tests::low_quality_faces_do_not_seed`, `cluster::tests::clustering_is_deterministic`

## 15. Person type, resolver, visibility and events (`photos`)

Requires: photos group 15 ("Person filter"); photos group 17 ("Object resolution, client surface, settings and membership cleanup"); authorization group 1 ("Contracts in stube-sdk"); authorization group 6 ("Listing"); core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"); jobs-and-events group 13 ("Router and delivery lanes").

- [ ] 15.1 Contribute `AuthzTypeDef` `person`, `id_kind!` for `photos/person` and the `EventType`s `created|updated|merged|deleted` (`client_visible: false`, data without names); prove with failing tests `authz::tests::guest_cannot_view_person`, `events::tests::person_event_data_has_no_name`, `events::tests::merged_event_carries_into`, `tests/persons.rs::client_stream_never_carries_person_events`
- [ ] 15.2 Implement the visible-face rule (pre-filter up to 20,000 visible assets, post-filter with `PhotosStore::visible_assets` above); prove with failing tests `tests/persons.rs::person_only_in_private_photos_is_hidden`, `tests/persons.rs::post_filter_mode_finds_visible_face`
- [ ] 15.4 Implement `PhotoIntelligence::person_assets` (visible assets of a visible person, `not-found` otherwise) for Photos' `person=` filter; prove with failing tests `tests/persons.rs::person_assets_lists_only_visible_assets`, `tests/persons.rs::person_assets_not_found_for_guest`, `tests/persons.rs::person_assets_not_found_for_invisible_person`
- [ ] 15.3 Add the `ObjectResolver` for `photos/person`; prove with failing test `tests/persons.rs::resolver_drops_invisible_person`

## 16. Person and face reads, thumbnails (`photos`)

Requires: api-gateway group 11 ("Sealed cursors (scope `server`)").

- [ ] 16.1 Add `GET /persons` (cursor, `include_hidden`, `q`) and `GET /persons/{id}`; prove with failing tests `tests/persons_api.rs::list_orders_by_visible_face_count_then_id`, `tests/persons_api.rs::order_ignores_faces_on_hidden_assets`, `tests/persons_api.rs::guest_list_is_403`, `tests/persons_api.rs::invisible_person_is_404`, `tests/persons_api.rs::faces_off_lists_nothing`
- [ ] 16.2 Add `GET /persons/{id}/faces` and `GET /assets/{id}/faces` (asset `view` and `photos/person` `view`); prove with failing tests `tests/persons_api.rs::faces_limited_to_viewable_assets`, `tests/persons_api.rs::asset_faces_404_for_invisible_asset`, `tests/persons_api.rs::asset_faces_403_for_guest`, `tests/persons_api.rs::asset_faces_404_for_link_principal`, `tests/persons_api.rs::persons_404_for_link_principal`
- [ ] 16.3 Add `GET /faces/{id}/thumbnail` (crop of `PhotosStore::preview`, resize, WebP, LRU, `Cache-Control: private`; asset `view` and `photos/person` `view`); prove with failing tests `tests/persons_api.rs::thumbnail_is_160px_webp`, `tests/persons_api.rs::thumbnail_of_private_asset_is_404`, `tests/persons_api.rs::thumbnail_403_for_guest`, `tests/persons_api.rs::thumbnail_404_for_link_principal`

## 17. Person mutations (`photos`)

Requires: api-gateway group 2 ("stube-sdk: conditional requests and pagination types (scope `core`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)").

- [ ] 17.1 Add `PATCH /persons/{id}` (merge patch, `If-Match`, events, search refresh); prove with failing tests `tests/persons_api.rs::rename_publishes_updated`, `tests/persons_api.rs::stale_if_match_is_412`, `tests/persons_api.rs::long_name_is_400_with_pointer`, `tests/persons_api.rs::guest_patch_is_403`, `tests/persons_api.rs::patch_retry_replays`
- [ ] 17.2 Add `POST /persons/{id}/merge`; prove with failing tests `tests/persons_api.rs::merge_moves_faces_and_publishes_merged`, `tests/persons_api.rs::merge_into_itself_is_400`, `tests/persons_api.rs::merge_unknown_source_is_404`, `tests/persons_api.rs::guest_merge_is_403`, `tests/persons_api.rs::merge_retry_moves_once`
- [ ] 17.3 Add `POST /persons/{id}/split` and `PUT /faces/{id}/person`; prove with failing tests `tests/persons_api.rs::split_creates_manual_person`, `tests/persons_api.rs::split_foreign_face_is_400`, `tests/persons_api.rs::split_invisible_face_is_404`, `tests/persons_api.rs::assign_null_rejects_and_requeues`, `tests/persons_api.rs::assign_to_invisible_person_is_404_without_name`, `tests/persons_api.rs::guest_assign_is_403`, `tests/persons_api.rs::split_retry_creates_one_person`
- [ ] 17.4 Add `DELETE /persons/{id}` with suppressions; prove with failing tests `tests/persons_api.rs::delete_person_writes_suppressions`, `tests/persons_api.rs::member_delete_is_403`, `tests/persons_api.rs::delete_retry_replays_204`
- [ ] 17.5 Return 409 `faces-disabled` for mutations while off; prove with failing test `tests/persons_api.rs::mutation_while_off_is_409`

## 18. Re-cluster runs (`photos`)

- [ ] 18.1 Add `POST /intelligence/recluster` and `GET /intelligence/recluster/{id}` with the table `ml_recluster_runs` and its single-active-run index; prove with failing tests `tests/recluster.rs::second_run_is_409`, `tests/recluster.rs::member_recluster_is_403`, `tests/recluster.rs::recluster_retry_replays_run`, `tests/recluster.rs::other_household_run_is_404`
- [ ] 18.2 Implement `photos.faces-recluster` with the table `ml_recluster_memory` (reset auto faces, dissolve unnamed persons, cluster, reuse IDs by majority, events, refresh); prove with failing tests `tests/recluster.rs::named_persons_and_manual_faces_survive`, `tests/recluster.rs::dissolved_person_id_reused_by_majority`, `tests/recluster.rs::a_rejected_face_does_not_return_to_a_reused_id`

## 19. Opt-in, opt-out purge, asset deletion (`photos`)

Requires: photos group 5 ("Ingestion subscriber and asset lifecycle"); photos group 17 ("Object resolution, client surface, settings and membership cleanup"); photos group 19 ("Exporter"); jobs-and-events group 13 ("Router and delivery lanes"); core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)"); core-foundation group 18 ("Module data purge (`stube`)").

- [ ] 19.1 Reconcile reacts to `face_recognition` turning on (flag all rows, enqueue processing) and off (stop processing, keep data), and let `photos.ml-forget` keep the state rows that faces still use; prove with failing tests `tests/ml_privacy.rs::faces_off_by_default`, `tests/ml_privacy.rs::opt_in_queues_existing_photos_within_one_reconcile`, `tests/ml_privacy.rs::opt_off_stops_detection_and_keeps_data`, `tests/ml_privacy.rs::switching_the_search_off_keeps_faces_waiting`, `tests/ml_privacy.rs::faces_are_written_while_the_search_is_off`
- [ ] 19.2 Add `DELETE /api/photos/v1/faces` (REST only, household `manage`, `core:admin`, `Replay`, 409 `faces-enabled` while on) and `photos.faces-purge` (batches of 1,000, events, person document removal, imported regions deleted, sidecar refresh, suppressions kept); prove with failing tests `tests/ml_privacy.rs::delete_faces_purges_all_faces_and_persons`, `tests/ml_privacy.rs::delete_faces_while_enabled_is_409`, `tests/ml_privacy.rs::delete_faces_denied_for_member`, `tests/ml_privacy.rs::delete_faces_retry_replays_job`, `tests/ml_privacy.rs::purge_keeps_suppressions`, `tests/ml_mcp.rs::no_tool_deletes_all_faces`
- [x] 19.3a Prove that deleting a photo removes its vector, its reading state (both by the foreign keys of D7) and queues the removal of its search document in one transaction; prove with failing tests `reading::tests::deleted_asset_removes_its_vector_in_same_transaction` and `reading::tests::rolled_back_delete_keeps_the_vector`
- [ ] 19.3 Extend `PhotoIntelligence::asset_deleted` for faces (faces, state, suppressions, imported regions; unnamed empty persons with events); prove with failing tests `tests/ml_privacy.rs::deleted_asset_removes_faces_in_same_transaction`, `tests/ml_privacy.rs::rolled_back_delete_keeps_faces`, `tests/ml_privacy.rs::unnamed_empty_person_deleted_named_kept`
- [ ] 19.4 Verify module purge and export behaviour; prove with failing tests `tests/ml_privacy.rs::module_purge_removes_all_ml_rows` and `tests/ml_privacy.rs::export_contains_no_embeddings`
- [x] 19.5 Act on `semantic_search` in `photos.ml-kick` and add `photos.ml-forget` (D14), also without a worker, and measure it with 20,000 synthetic photos; prove with failing tests `reading::tests::switching_off_removes_vectors_state_and_the_vectors_of_the_documents`, `reading::tests::more_vectors_than_one_step_deletes_are_all_deleted`, `reading::tests::results_from_before_the_deletion_are_discarded_though_it_is_on_again`, `reading::tests::other_household_keeps_its_vectors`, `reading::tests::switching_off_works_without_a_worker`, `reading::tests::switched_off_before_the_first_kick_leaves_no_row`, `reading::tests::switching_on_again_reads_the_library_again`, `reading::tests::a_late_deletion_leaves_what_was_read_since`, and through the server and its search index `stube` `tests/photos_reading.rs::an_admin_and_no_member_takes_the_vectors_out_of_the_index`

## 20. Intelligence status and MCP tools (`photos`, `mcp`)

Requires: photos group 16 ("Search source, facade and status"); photos group 18 ("MCP tools, resources and parity"); mcp-host group 1 ("Contribution contract in stube-sdk"); mcp-host group 6 ("Core tools and parity harness"); mcp-host group 9 ("Confirmation of destructive tools"); mcp-host group 10 ("Idempotency over MCP").

- [x] 20.1a Add `GET /api/photos/v1/status` and `photos_status` with `intelligence.semantic` (`enabled`, `reading`) and, for household `manage` only, `intelligence.worker.state`; nothing else yet; prove with failing tests `tests/ml_api.rs::status_says_reading_until_the_library_is_read`, `::status_of_a_non_member_is_refused`, `::admin_learns_that_no_worker_is_configured`, `::worker_is_unreachable_after_ten_minutes`, `::member_status_has_no_worker_state` (also a guest), `::status_needs_the_scope`, each over REST and MCP with the same answer, and `reading::tests::a_worker_that_answers_again_is_not_silent_any_more`
- [ ] 20.1 Implement the rest of `PhotoIntelligence::status` filling the `intelligence` section of Photos' `GET /status` and `photos_status` (counts only for `manage`, 2 s probe); prove with failing tests `tests/ml_api.rs::member_status_has_no_counts`, `tests/ml_api.rs::admin_status_has_counts`, `tests/ml_api.rs::status_rest_and_mcp_match`, `tests/ml_api.rs::worker_down_status_unreachable`
- [ ] 20.2 Add the read-only tools `photos_list_persons`, `photos_get_person`, `photos_list_person_faces`, `photos_list_asset_faces` with parity cases; prove with failing test `tests/ml_mcp.rs::read_tools_match_rest`
- [ ] 20.3 Add `photos_update_person`, `photos_split_person`, `photos_assign_face`, and the destructive `photos_merge_persons` and `photos_delete_person` (`DeletesData`); prove with failing tests `tests/ml_mcp.rs::write_tools_match_rest`, `tests/ml_mcp.rs::delete_person_needs_confirmation`, `tests/ml_mcp.rs::merge_needs_confirmation`, `tests/ml_mcp.rs::retried_tool_call_runs_once`
- [x] 20.5 On the web, add the switch "Find photos by what they show" to System → Search for people who manage the household, with a question before switching off that says what is deleted, the line for admins when no worker is set up or answers, and the "still reading" line to photo results in the launcher (German and English); prove with failing tests in `web/system` `the_switch_is_missing_for_a_member`, `switching_off_asks_first`, `a_refused_change_goes_back`, `an_admin_reads_that_no_worker_is_set_up`, `an_admin_reads_that_the_worker_does_not_answer`, `no_worker_line_when_switched_off`, and in `web/shell` `photo_results_say_that_photos_are_still_read`, `no_line_when_the_reading_is_done`, `does_not_ask_about_photos_without_the_app`
- [ ] 20.6 Let photo search in `stube_core` stop asking for `mode=lexical`, and show the line in the Photos app and Hub; prove with failing tests `photos_search_client_test.dart::asks_for_the_servers_default_mode`, `photos_search_screen_test.dart::says_that_photos_are_still_read`, `::shows_only_what_the_server_returned`

## 21. Performance gate (`photos`, `ml`)

Requires: jobs-and-events group 7 ("Worker processes and shutdown").

- [ ] 21.1 Add a synthetic dataset generator (20k assets in CI, 200k on demand; seeded embeddings and faces) and the photos perf tests for person listing, clustering per face and semantic query; prove with failing test `tests/perf.rs::person_list_p95_within_budget` (budget from the CI baseline; ignored unless `STUBE_PERF=1`)
- [ ] 21.2 Run `stube-ml bench` and the 200k perf tests on reference hardware, record the results and measured table sizes in `docs/ml-performance.md`, and adjust D8/D16 numbers in this change if they differ; verify by reviewing the report against the D16 targets

## 22. OpenAPI, Dart client, skill and docs

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"); api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)").

- [ ] 22.1 Regenerate the Dart client for the new photos endpoints and update affected apps; prove with failing test `clients/packages/stube_api/test/photos_persons_test.dart::decodes_person_list_fixture`
- [ ] 22.2 Update `.claude/skills/stube-module/SKILL.md` with "ML work goes through the `stube-ml` worker via `stube-ml-proto`, on the `ml` queue; never load models in a module"; verify by reading the rendered skill
- [x] 22.3a Finish the guide `docs/operations/photo-worker.md` for the first release, without its note that nothing uses the worker yet, and add it to `website/guides.mjs`: starting the worker, what it needs (memory, disk, measured time), origin, licence and check of the model, installing it without internet, what is stored, what switching the search off does (Stube deletes what it read in the photos within a few minutes, the photos themselves and their words stay findable, and switching it on again reads everything anew), switching it off; verify with the website build and its tests
- [ ] 22.3b Before the worker goes on a real server, follow the guide `docs/operations/photo-worker.md` on a fresh Compose installation, and start a worker without internet from a copy of the volume `models` as the guide describes; correct the guide where it differs
- [ ] 22.3 Extend it as `docs/photo-intelligence.md` (operator: profiles, hardware, `fetch-models`, offline install, CPU-only limits, privacy, opt-in and `DELETE /faces` for household admins, model licences and sources); verify by following it on a fresh install in task 25.4

## 23. Integration and verification

- [ ] 23.1a Add an end-to-end test with the tiny models and the real `stube-ml` binary: upload, reading, search by what the photo shows as its owner and as another member, switching off, and check the same with two accounts in the web launcher and against the Photos app's client; prove with failing test `tests/e2e_photo_search.rs::photo_is_found_by_its_owner_only`
- [ ] 23.1 Add an end-to-end test with the tiny models and the real `stube-ml` binary: upload, embedding, semantic search, opt-in, clustering, rename, search by name, `DELETE /faces`; prove with failing test `tests/e2e_photo_intelligence.rs::photo_to_person_search_round_trip`

## 24. Container image

Tasks 24.1 to 24.5 also cover distribution 12.1, 3.4 (the token) and the ML part of 13.4 for Compose.

- [x] 24.1 Add `server/crates/stube-ml/Dockerfile` (D19: digest-pinned bases, `--locked` build, hash-verified ONNX Runtime for the CPU, user 10001, empty `/models`, `ENTRYPOINT ["stube-ml"]`, `CMD ["serve"]`, `HEALTHCHECK` with `stube-ml healthcheck`, `/licenses`); prove with failing tests `deploy/tests/ml_image_test.sh::runs_non_root_with_read_only_root` and `deploy/tests/ml_image_test.sh::has_no_model_files`, and `scripts/tests/test_check_deploy.py::test_the_worker_image_pins_its_bases_and_downloads`
- [x] 24.2 Make `serve` reach readiness from a pre-seeded `/models` on a network without egress, and `fetch-models` write only under `/models`; prove with failing tests `deploy/tests/ml_image_test.sh::serve_reaches_ready_without_egress` and `deploy/tests/ml_image_test.sh::fetch_models_writes_only_models_dir`
- [x] 24.3 Add the CI job building the image on changes under `server/crates/stube-ml*` and running `deploy/tests/ml_image_test.sh` (actions pinned to full SHAs), and publish it beside the server's after CI passes on main, built again only when something that goes into it changed; prove with failing tests `scripts/tests/test_ml_image.py`, `scripts/tests/test_check_deploy.py::test_the_worker_image_is_built_in_ci_and_published_from_main` and the new paths of `scripts/tests/test_pr_jobs.py::test_inputs`
- [x] 24.4 Wire the Compose profile `ml`: limits of D0 changeable in `.env`, `ml_url` and token for the server; measure memory and time per photo inside the limits with 500 synthetic or freely licensed photos and correct D0 if they differ; prove with failing tests `scripts/tests/test_check_deploy.py::test_ml_has_the_stated_limits`, `::test_ml_is_off_without_its_profile`, `::test_stube_and_ml_read_the_same_token_file`, and measure with `deploy/tests/ml_image_test.sh::reads_500_photos_within_the_limits`
- [x] 24.6 Write the guide's step for starting the worker, for this repository's Compose files and for a plain Compose file without `.env` or profiles: the services, volumes, networks, limits, server settings and token to add; prove with failing test `scripts/tests/test_check_deploy.py::test_plain_compose_example_of_the_guide_matches_the_stack` and `deploy/tests/ml_image_test.sh::the_plain_example_creates_a_token_and_keeps_it`
- [x] 24.5 Create `/keys/ml/token` in `provision.sh` when it is missing or too short and never replace a good one; prove with failing test `deploy/tests/ml_token_test.sh::created_once_and_kept`

## 25. Search degradation amendment

Requires: search-and-activity group 7 ("Semantic search and fusion"); search-and-activity group 10 ("Search REST, MCP and discovery"); search-and-activity group 11 ("Reindex").

- [x] 25.1 Give the semantic list a 2-second budget; on an embedder error or timeout, `hybrid` returns lexical-only results with `semantic: false`, `semantic` mode answers 503 `urn:stube:problem:search:semantic-unavailable` with `Retry-After`, and successful hybrid responses carry `semantic: true`; prove with failing tests `index::tests::hybrid_degrades_to_lexical_when_embedder_fails`, `index::tests::semantic_mode_is_503_when_embedder_fails`, `index::tests::slow_embedder_times_out_after_two_seconds`, `index::tests::degraded_results_still_authorization_filtered`, `index::tests::text_is_embedded_before_the_transaction`, `index::tests::a_search_without_a_type_that_has_vectors_asks_no_embedder`
- [x] 25.2 Return the `semantic` member identically over REST and `core_search` and update the OpenAPI schema and parity case; prove with failing test `stube/tests/parity.rs::degraded_search_rest_and_mcp_match`
- [ ] 25.3 Add the instance job `core.search-space-purge` enqueued at startup for spaces present but not declared (1,000 rows per transaction, then drop the space's HNSW index); prove with failing tests `tests/search_spaces.rs::retired_space_vectors_are_deleted`, `tests/search_spaces.rs::retired_space_index_is_dropped`, `tests/search_spaces.rs::declared_space_untouched`
- [x] 25.5 Look at the nearest `[search] semantic_scan_max` candidates for callers above `prefilter_limit` (D20), check them all in batches (`Authz::check_batch` reads many objects at once), keep the nearest `scan_window` the caller may view, and send the answer no earlier than `semantic_floor_ms`; set both from a measurement with 21,000 and 100,000 synthetic vectors; prove with failing tests `batch::tests::a_batch_of_a_principal_reads_all_objects_at_once` (`stube-authz`), `index::tests::own_match_behind_600_private_ones_below_the_limit`, `index::tests::own_match_behind_600_private_ones_above_the_limit`, `index::tests::hidden_matches_change_neither_results_counts_nor_continuation`, `index::tests::the_bound_is_not_revealed`, `index::tests::the_floor_covers_the_longest_search`
- [ ] 25.4 Run `make check` and the project `verify` skill
