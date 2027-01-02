# Tasks

Each group is one PR (< ~500 changed lines). This is change 8, last in the R1 order: changes 1–7 have landed before it starts, so no group carries a `Requires:` line. Integration tests run against the Postgres test harness from `stube-db`. Test names are the failing tests to write first.

## 1. Search contracts in stube-sdk

- [x] 1.1 Add `search.rs` types (`IndexDocument`, `Facet`, `Embedding`, `EmbeddingSpace`, `SearchQuery`, `SearchPage`, `SearchError`; `#[non_exhaustive]` with constructors) and `IndexDocument::validate`; prove with `search::tests::rejects_foreign_global_id`, `rejects_body_over_256_kib`, `rejects_negative_revision`, `rejects_dimension_mismatch`, `rejects_non_finite_vector`.
- [x] 1.2 Add the `Search` and `QueryEmbedder` traits (`BoxFuture`, `&mut HouseholdTx`), the contribution types `SearchSource` / `DocumentSource` / `DocumentPage`, and the capability-gated `ctx.search()`; prove with `ctx::tests::search_without_capability_is_capability_error`, `search_rejects_document_of_other_module` and `contributions::tests::collects_search_sources`.

## 2. Activity contracts and WIT

- [x] 2.1 Add `activity.rs` (`ActivityType` with six types, `NewActivity` with target/origin, `FeedQuery`, `FeedPage`, `ActivityError`, `Activity` trait, capability-gated `ctx.activity()`) with per-type validation; prove with `activity::tests::move_without_origin_is_invalid`, `add_without_target_is_invalid`, `rejects_foreign_object`, `activity_type_serialises_as_as2_name`.
- [x] 2.2 Add the `search` / `activity` WIT interfaces, the `search-source` record and the `search-documents` export; prove with `wit::tests::search_and_activity_wit_parses` and `wit::tests::package_version_matches_contract_version`.

## 3. stube-search crate, configuration, schema and spaces

- [x] 3.1 Create crate `server/crates/stube-search` registering the `[search]` section (R45); prove with `config::tests::retention_below_30_days_is_rejected` and `config::tests::unknown_search_key_fails_startup`.
- [x] 3.2 Add the forward-only migration `0001_search_activity.sql` (D2) using only R22 helpers; prove with `migrations::tests::search_tables_enforce_tenant_rls`, `instance_scope_can_delete_but_not_insert` and the core-foundation startup policy check passing.
- [x] 3.3 Build the in-memory space registry from contributions and create the per-space HNSW index in an `InstanceTx`; prove with `spaces::tests::creates_hnsw_index_per_space` and `redeclared_dimension_refuses_startup`.

## 4. Index submission and drain

- [x] 4.1 Implement `Search::index` (pending upsert under the shared advisory lock, enqueue `core.search-index` with dedup key `drain`); prove with `index::tests::rolled_back_transaction_queues_nothing`, `coalesces_to_highest_revision`, `burst_enqueues_one_job`, `queued_delete_wins_over_equal_or_lower_upsert`, `refresh_does_not_replace_newer_queued_upsert`, `remove_replaces_queued_upsert_at_equal_revision`.
- [x] 4.2 Implement the drain job (D3 rules, per-row savepoints, generation stamping, locked final check, disabled-module skip); prove with `index::tests::stale_revision_is_ignored`, `refresh_reindexes_equal_revision`, `oversized_tsvector_falls_back_to_truncated_body`, `submission_during_final_check_is_not_stranded`, `drain_started_before_run_stamps_new_generation`, `language::tests::maps_bcp47_primary_subtag`.

## 5. Deletion and purges

- [x] 5.1 Implement `Search::remove`, subscriber `core.search-object-deleted`, the tombstones table and recurring `core.search-purge`; prove with `delete::tests::delete_event_removes_document`, `delete_of_never_indexed_object_succeeds`, `redelivered_delete_is_noop`, `late_index_does_not_resurrect`, `purges_tombstones_after_tombstone_days`.
- [x] 5.2 Implement subscriber `core.search-household-deleted` (`InstanceTx`, enqueue only) with the deduplicated instance job `core.search-household-purge` (1,000-row batches over all seven tables), plus `core.search-module-purged` with the batched job `core.search-module-purge`; prove with `purge::tests::deleted_household_leaves_no_rows_even_if_household_jobs_cancelled`, `household_purge_commits_in_batches_of_1000`, `household_purge_enqueued_once_on_redelivery`, `interrupted_purge_resumes`, `module_purge_removes_only_that_module`. Amended: nothing ever started the household half; `household-deletion` 5.3 removes it. Amended (D9): module rows are now deleted in the module purge's own transaction; the subscriber and job stay as no-ops for one release.

## 6. Full-text query and household language

- [x] 6.1 Implement lexical candidates, filters (type, facet, time) and browse ordering in pre-filter form; prove with `query::tests::stems_in_household_language`, `matches_exact_token_across_languages`, `facet_filter_ands_keys_ors_values`, `browse_orders_by_updated_at`.
- [x] 6.2 Implement the settings service (read with `view`, write with `manage`, reindex trigger); prove with `settings::tests::unknown_language_is_unsupported_language_problem`, `member_cannot_change_language`, `changing_language_starts_reindex`.

## 7. Semantic search and fusion

- [x] 7.1 Implement the semantic list with the exact household scan up to `exact_scan_max`, then HNSW with iterative scan, and `max_distance`; prove with `semantic::tests::returns_vector_match_without_shared_words`, `small_household_in_large_space_has_full_recall`, `drops_candidates_beyond_max_distance`.
- [x] 7.2 Implement RRF fusion over visible lists and mode selection; prove with `rank::tests::rrf_ranks_document_in_both_lists_first`, `ties_break_by_updated_at_then_id`, `hybrid_falls_back_to_lexical_without_embedder`, `semantic_mode_without_embedder_is_semantic_unavailable_problem`.

## 8. Authorization filtering, scopes and enablement

- [x] 8.1 Implement pre-filter (`list_objects` up to `prefilter_limit`) and post-filter (`check_batch` over the full `scan_window`, ranks after filtering, response floor); prove with `authz::tests::hidden_document_not_returned`, `revoked_share_hides_document_without_resubmit`, `hidden_matches_do_not_reorder_visible_results` (both modes), `prefilter_paginates_and_narrows_types_under_threshold`, `prefilter_uses_post_filter_for_unbounded_all_object_grants`, `prefilter_does_not_transfer_visibility_across_types`, `empty_scoped_map_blocks_both_filter_modes`, `post_filter_checks_whole_window`, `post_filter_response_meets_floor`.
- [x] 8.2 Restrict sources by `core:read`, `<module>:read` and household module enablement; prove with `scopes::tests::files_only_token_sees_only_files`, `missing_core_read_is_forbidden`, `no_module_scope_returns_empty`, `disabled_module_hidden_and_reenabled_visible`.

## 9. Rendering, facets and cursors

- [x] 9.1 Render items through `ObjectResolver` summaries with snippets from the first 16 KiB; prove with `render::tests::renamed_object_shows_current_title`, `resolver_omission_drops_item_and_refills_page`, `index::tests::browse_refills_past_resolver_omissions`.
- [x] 9.2 Implement facet counts over visible matches with `facets_exact`; prove with `facets::tests::counts_exclude_hidden_documents`, `hidden_only_facet_value_returns_empty`, `facets_exact_false_in_post_filter`, `index::tests::post_filter_page_reports_inexact_facets`.
- [x] 9.3 Implement sealed cursors (shown-ID hashes for ranked, last-shown keyset for browse); prove with `cursor::tests::no_repeats_while_documents_are_indexed`, `cursor_of_other_user_is_invalid_cursor_problem`, `cursor_for_other_query_is_invalid_cursor_problem`, `hidden_only_matches_yield_null_cursor`, `query::tests::browse_scan_uses_window_beyond_public_page_limit`.

## 10. Search REST, MCP and discovery

- [x] 10.1 Register `GET /api/v1/search` and the settings routes as `RouteSpec`s (D8 meta) with OpenAPI; prove with `http::tests::search_returns_visible_items`, `search_unauthenticated_is_401_problem`, `link_principal_settings_is_403_problem`, `put_settings_member_is_403_problem`, `put_settings_replays_same_idempotency_key`.
- [x] 10.2 Register `core_search` as a `ToolSpec` of the `core` pseudo-module with a `ParityCase` and untrusted-output marking; prove with `parity::core_search_matches_rest`, `mcp::tests::core_search_invalid_limit_is_validation_problem`, `core_search_denied_returns_no_items`, `no_search_admin_tools_listed`.
- [x] 10.3 Add the top-level `search` discovery object; prove with `discovery::tests::lists_semantic_spaces_with_embedder` and `semantic_spaces_empty_without_embedder`.
- [x] 10.4 Regenerate the Dart client in `clients/` from the OpenAPI document and verify `make dart-check` passes (no app consumes search yet).

## 11. Reindex

- [x] 11.1 Implement reindex runs (generation bump, paging enabled sources with `refresh`, inline drain, locked sweep, `dev.stube.core.reindex.completed`); prove with `reindex::tests::unchanged_documents_survive`, `write_during_run_survives`, `vanished_document_removed`, `emits_completed_event`.
- [x] 11.2 Register `POST /api/v1/search/reindex` and `GET /api/v1/search/reindex/{id}`; prove with `http::tests::reindex_member_is_403_problem`, `reindex_replays_same_idempotency_key`, `concurrent_reindex_is_reindex_in_progress_problem`, `get_run_member_is_403_problem`, `run_of_other_household_is_404_problem`, then regenerate the Dart client and verify `make dart-check` passes.

## 12. Activity recording and lifecycle

- [x] 12.1 Implement `Activity::record` (validation, `published` clamp, outbox event `dev.stube.core.activity.created`); prove with `activity::tests::rolled_back_transaction_records_nothing`, `activity::tests::committed_activity_emits_created_event`, `activity::tests::future_published_is_clamped`, and `stube_sdk::ctx::tests::activity_without_capability_is_capability_error`.
- [x] 12.2 Implement `core.activity-object-deleted`, activity deletion in the household and module purge subscribers, and recurring `core.activity-purge`; prove with `lifecycle::tests::delete_keeps_only_delete_activity`, `purge::tests::deleted_household_leaves_no_rows_even_if_household_jobs_cancelled`, `purge::tests::module_purge_removes_only_that_module`, and `lifecycle::tests::purges_older_than_retention`.

## 13. Activity feed reads

- [x] 13.1 Implement visibility (object/target/origin; Delete via origin), pre/post-filter, scopes and enablement, and `?object=`; prove with `feed::tests::hidden_activity_not_returned`, `add_to_private_album_hidden`, `delete_visible_through_origin_as_tombstone`, `moved_file_history_follows_new_place`, `object_feed_includes_target_and_origin`, `invisible_object_is_404`, `activity_source_without_module_scope_is_hidden`, `activity_from_disabled_module_is_hidden`.
- [x] 13.2 Implement resolver rendering, aggregation with minted IDs, and sealed keyset cursors; prove with `aggregate::tests::forty_adds_become_one_collection_with_own_id`, `partial_visibility_counts_visible_only`, `fifteen_minute_gap_splits_burst`, `aggregate_never_repeats_across_pages`, `render::tests::former_member_actor_has_no_name`.

## 14. Activity REST and MCP

- [x] 14.1 Register `GET /api/v1/activity` returning an `OrderedCollectionPage`, and `core_activity` with a `ParityCase`; prove with `http::tests::activity_feed_is_ordered_collection_page`, `activity_unauthenticated_is_401_problem`, `activity_cursor_of_other_user_is_invalid_cursor_problem`, `parity::core_activity_matches_rest`, `mcp::tests::core_activity_invisible_object_is_404_problem`, then regenerate the Dart client and verify `make dart-check` passes.
- [x] 14.2 Preserve collection rendering for Delete bursts, test MCP denial against an existing private object, align the ActivityStreams media type with OpenAPI and Dart generation, and prove capped hidden-row continuation behavior with `core_activity_delete_burst_renders_collection`, `mcp::tests::core_activity_invisible_object_is_404_problem`, `activity_hidden_scan_cursor_reaches_older_visible_activity_opaquely`, and `activity_exhausted_hidden_scan_has_no_continuation`.
- [x] 14.3 Render Delete burst samples as ID-only Tombstones without resolving deleted objects, withhold an open trailing burst across the 20,000-candidate scan boundary, and assert a successful MCP activity page; prove with `core_activity_delete_burst_renders_collection`, `activity_delete_burst_samples_are_id_only_tombstones`, `activity_delete_burst_ignores_an_unavailable_deleted_target`, `feed::tests::burst_across_scan_boundary_is_one_aggregate`, `withheld_burst_is_reauthorized_when_the_cursor_continues`, `timeline_gap_closes_trailing_group_despite_older_candidates`, and `aggregate::tests::group_closes_on_timeline_gap_full_burst_or_other_kind`.
- [x] 14.4 Replace the partial-burst fallback with a carried withheld group: the cursor follows the scan frontier and carries up to 999 activity IDs that count against the 20,000-row budget and are reauthorized on every request; hide a `Delete` without origin even with a visible target; clamp MCP `limit` like REST. Prove with `feed::tests::open_group_that_starts_the_scan_is_withheld_until_whole`, `revocation_strips_members_withheld_from_a_group_that_starts_the_scan`, `burst_spanning_several_windows_is_emitted_once_and_whole`, `revocation_strips_members_carried_across_several_windows`, `carry_round_trips_at_its_maximum_and_refuses_more`, `delete_without_origin_is_invisible_even_with_a_visible_target`, `http::tests::activity_withheld_burst_at_maximum_carry_follows_the_next_url`, and `parity::core_activity_clamps_an_oversized_limit_like_rest`.

## 15. Integration

- [ ] 15.1 Add the end-to-end test `server/crates/stube/tests/search_activity.rs`. A fake module indexes, records, moves, deletes and reindexes, and the test asserts REST and MCP results for two members with different access, plus a household deletion; verify it passes.
- [ ] 15.2 Run `make check` and the project `verify` skill; both pass.

## 16. Queues of their own

- [x] 16.1 Run index jobs and rebuilds on their own queues, and give the place back after a turn (D3); prove with `stube-search` `new_documents_and_other_jobs_do_not_wait_for_a_rebuild`, `another_household_does_not_wait_for_a_rebuild`, `a_new_document_that_a_rebuild_read_first_does_not_wait_with_the_rebuild`, `a_rebuild_ends_while_changes_keep_coming`, `a_change_and_a_page_of_a_rebuild_with_the_same_document_do_not_deadlock`, `a_drain_leaves_the_rest_to_a_new_job_after_its_turn`, `a_change_written_while_a_drain_fails_is_indexed` and `a_change_written_while_the_server_stops_is_indexed_after_the_start`.
- [x] 16.2 Run the search jobs that an older server queued (`jobs-and-events` 23.1); prove with `search_jobs_of_an_older_server_still_run`.
