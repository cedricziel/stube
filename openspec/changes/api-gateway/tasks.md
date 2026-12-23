# Tasks

Each group is one PR (under ~500 changed lines). Within a task, write the named test first and watch it fail. Groups 1 to 17 need only core-foundation; groups 18 to 20 wait for the change named in their `Requires:` lines.

## 1. stube-sdk: extractors and route contracts (scope `core`)

- [x] 1.1 Add `utoipa` (with `macros`, R65, re-exported as `stube_sdk::openapi`; `http` is already a dependency, and `futures` is added by the first task that uses it, since an unused dependency is a lint warning); `cargo tree -p stube-sdk -e normal` shows no crate outside R5/R65 plus core-foundation's list.
- [x] 1.2 `FromRequestParts` for core-foundation's `Principal`, `Option<Principal>` and `HouseholdPrincipal`; failing tests `principal_extractor_rejects_anonymous_with_401_problem`, `principal_extractor_reads_principal_from_extensions`, `household_principal_without_household_is_403_household_required`.
- [x] 1.3 `IntoResponse for Problem` (core-foundation group 2 already implements it, so the test passes from the start and pins the contract); test `problem_response_has_problem_json_content_type_and_status`.
- [x] 1.4 `RouteSpec`, `ProtocolSpec`, `RouteMeta` (defaults by method; `ScopeLevel::ByMethod` for protocol routes), `Deprecation`, registered as R25 contribution types; failing tests `route_meta_defaults_write_for_post`, `deprecation_shorter_than_180_days_is_rejected`.

## 2. stube-sdk: conditional requests and pagination types (scope `core`)

- [x] 2.1 `ETag`, `IfMatch`, `IfNoneMatch`, `NotModified` with coding-suffix stripping; failing tests `if_match_mismatch_returns_412_precondition_failed`, `if_match_star_matches_existing`, `if_match_accepts_gzip_suffixed_etag`, `if_none_match_hit_returns_304_with_etag`.
- [x] 2.2 `PageRequest`, `Page<T>`, `Cursors` and `Changes` service traits, `ChangeFilter` trait, `SyncState` encoding, `Idempotency` trait and types; failing tests `limit_defaults_to_50_and_clamps_to_200`, `page_serializes_next_cursor_null`, `sync_state_round_trips_epoch_and_seq`, `garbage_sync_state_is_rejected`.

## 3. stube-gateway: route table and mounts (scope `server`)

- [x] 3.1 Crate `stube-gateway`, `RouteTable::build` from contributions, mount REST at `/api/v<n>` and `/api/<id>/v<n>`, protocol at `/dav/<id>/`; failing tests `module_route_is_mounted_under_module_prefix`, `module_v2_routes_mount_beside_v1`, `unknown_api_path_is_404_problem`, `propfind_reaches_protocol_handler`.
- [x] 3.2 Startup validation; failing tests `module_id_v2_fails_startup`, `protocol_route_outside_dav_fails_startup`, `duplicate_route_fails_startup`, `raw_error_format_on_rest_route_fails_startup`, `streaming_route_with_replay_idempotency_fails_startup`.
- [x] 3.3 `RouteLookup` layer (fail closed) and well-known redirects; failing tests `matched_route_without_metadata_is_500_and_handler_not_called`, `known_path_with_unregistered_method_is_405_with_allow`, `propfind_well_known_caldav_redirects_301`, `unclaimed_well_known_is_404`.

## 4. stube-gateway: outer layers (scope `server`)

- [x] 4.1 Request id and trace layers; failing tests `response_carries_generated_uuidv7_request_id`, `inbound_request_id_is_echoed_on_errors`.
- [x] 4.2 CORS from `[server.cors]` (section registered by the gateway); failing tests `preflight_from_allowed_origin_needs_no_token`, `preflight_allows_if_match_and_idempotency_key`, `expose_headers_include_etag_and_request_id`, `unlisted_origin_gets_no_cors_headers`, `unknown_server_cors_key_fails_startup`.
- [x] 4.3 Compression with ETag coding suffix; failing tests `gzip_applied_to_large_json_with_suffixed_etag`, `event_stream_not_compressed`.

## 5. stube-gateway: error rendering, limits, timeout, wiring (scope `server`)

- [x] 5.1 Error rendering by `ErrorFormat`; failing tests `handler_500_text_body_becomes_internal_without_detail`, `handler_400_text_body_becomes_validation_problem`, `panic_returns_500_internal_without_message`, `wrong_method_returns_405_method_not_allowed_with_allow`, `malformed_json_is_validation_400`, `raw_route_handler_error_passes_through`, `raw_route_pipeline_error_has_empty_body`.
- [x] 5.2 Body limit and timeout; failing tests `oversized_content_length_is_413_before_verifier_call`, `oversized_chunked_body_is_413`, `streaming_route_is_not_buffered`, `slow_handler_times_out_with_500_internal`, `streaming_route_has_no_timeout`.
- [x] 5.3 Switch `stube::app()` to the gateway (outer layers around every route; the route table filled in once module contexts exist); existing discovery and health tests stay green; new test `discovery_links_openapi`. The `DenyAll` verifiers move to 6.1, beside the `Authenticate` layer that consumes them.

## 6. stube-gateway: authentication and scopes (scope `server`)

- [x] 6.1 `Authenticate` with bearer/basic dispatch; `stube` registers `DenyAll` verifiers until group 18; `FakeVerifier`, `FakeAppPasswordVerifier`; failing tests `accepted_token_yields_principal`, `link_principal_has_no_account`, `verifier_rejection_is_401_invalid_token`, `rejected_token_on_public_route_is_401`, `missing_token_on_protected_route_is_401`, `app_password_on_protocol_route_yields_principal`, `app_password_on_api_route_is_401`, `protocol_401_challenges_basic_and_bearer`, `startup_fails_without_verifiers`.
- [x] 6.2 `RequireScope` from `RouteMeta`; failing tests `post_with_only_read_scope_is_403_insufficient_scope`, `admin_route_without_core_admin_is_403`, `get_with_read_scope_reaches_handler`.

## 7. stube-gateway: household binding and module enablement (scope `server`)

- [x] 7.1 `HouseholdBinding` (household active with a 30 s cache, module enabled via the `HouseholdModules` service and its 5 s cache, `Principal` into extensions); Postgres integration tests `deleted_household_token_is_401`, `unknown_household_token_is_401`, `module_disabled_for_household_is_404_before_handler`, `module_enabled_in_other_household_is_served`, `module_disabled_protocol_route_is_bare_404`, `cached_result_expires_after_30s`.
- [x] 7.2 Cross-household isolation through the pipeline with a test module using `ctx.begin(&TxScope::from_principal(&principal)?)`; integration test `other_household_object_is_404`.

## 8. stube-gateway: rate limiting and deprecation headers (scope `server`)

- [x] 8.1 `IpRateLimit` and `PrincipalRateLimit` (`[server.rate_limit]`, trusted proxies, eviction, map bound); failing tests `garbage_tokens_hit_ip_429_without_verifier_calls`, `ipv6_addresses_in_one_slash64_share_a_bucket`, `exceeding_client_limit_returns_429_with_retry_after`, `second_client_of_same_account_is_not_limited`, `account_aggregate_caps_many_clients`, `link_principals_are_keyed_by_link`, `untrusted_x_forwarded_for_is_ignored`.
- [x] 8.2 `Deprecation` layer; failing tests `deprecated_route_sends_deprecation_and_sunset`, `deprecated_route_error_keeps_deprecation_header`.

## 9. Idempotency store (scope `server`)

- [x] 9.1 Migration `0001_idempotency_keys.sql` (forward-only); failing tests `idempotency_table_is_household_isolated`, `instance_scope_can_select_and_delete_but_not_insert`, and core-foundation's startup policy check passes.
- [x] 9.2 REST fingerprint; failing tests `fingerprint_ignores_user_agent`, `fingerprint_changes_with_one_body_byte`, `fingerprint_fields_are_length_prefixed`.
- [x] 9.3 `PgIdempotency::begin/complete/abandon`; integration tests `first_begin_executes`, `completed_same_fingerprint_replays`, `different_fingerprint_is_422_before_takeover`, `live_lock_is_409_conflict`, `lapsed_lock_same_fingerprint_is_taken_over`, `superseded_ticket_complete_is_ignored`, `superseded_ticket_abandon_keeps_new_record`, `expired_record_is_ignored`, `key_value_is_stored_only_as_hash`.

## 10. Idempotency layer, sealing and sweeper (scope `server`)

- [x] 10.1 Idempotency layer; integration tests `identical_retry_replays_201_with_location_and_replayed_header`, `retry_of_denied_404_replays_404`, `unquoted_key_is_validation_400`, `key_on_get_creates_no_record`, `anonymous_post_with_key_creates_no_record`, `instance_admin_without_household_creates_no_record`, `response_500_is_not_stored`, `timed_out_request_is_not_stored`, `same_key_other_account_executes_independently`, `protocol_route_ignores_key`.
- [x] 10.2 `ReplaySealed` via `Sealer::derive("stube/idempotency/v1", …)`; failing tests `sealed_body_contains_no_plaintext_token`, `sealed_replay_returns_original_token`, `sealed_body_cannot_be_opened_with_other_key`.
- [x] 10.3 Expiry sweeper on `InstanceTx`; failing test `sweeper_deletes_only_expired_rows`.

## 11. Sealed cursors (scope `server`)

- [x] 11.1 `SealedCursors` over `Sealer::derive("stube/cursor/v1", …)`, registered as the `Cursors` service; failing tests `cursor_round_trips_for_same_caller_and_query`, `cursor_from_other_account_is_validation_400`, `cursor_with_changed_filter_is_validation_400`, `cursor_from_other_operation_is_validation_400`, `tampered_cursor_is_validation_400`.
- [x] 11.2 End-to-end paging through a test module; integration tests `walk_120_items_in_pages_of_50`, `invisible_items_never_appear_in_pages`.

## 12. Changes (scope `server`)

- [x] 12.1 Migration `0002_changes.sql`; failing tests `change_tables_are_household_isolated`, `instance_scope_can_prune_change_log`.
- [x] 12.2 `PgChanges::record/since` with epoch source defaulting to 0; integration tests `created_then_updated_reports_created_only`, `created_then_destroyed_reports_neither`, `concurrent_transaction_committing_late_is_not_skipped`, `truncates_on_transaction_boundary_with_has_more`, `single_transaction_larger_than_max_is_410`, `max_changes_zero_is_validation_400`, `state_older_than_retention_is_410`, `epoch_mismatch_is_410_cannot_calculate_changes`.
- [x] 12.3 Retention sweeper; failing test `change_log_entries_older_than_30_days_are_pruned`.
- [x] 12.4 Seal `SyncState` with `Sealer::derive("stube/sync-state/v1", household)`, AAD (account or link id, household, collection); failing tests `edited_state_with_current_epoch_and_older_seq_is_410`, `state_from_other_account_is_410`, `state_from_other_collection_is_410`, `state_does_not_expose_epoch_or_seq_in_plaintext`.
- [x] 12.5 `ChangeFilter` passed to `PgChanges::since`, applied to `created`/`updated` (`visible`) and `destroyed` (`was_visible`) after truncation; integration tests through a test module `hidden_created_updated_and_destroyed_ids_are_omitted`, `visible_and_hidden_updates_in_one_delta_return_only_visible`, `destroyed_visible_object_is_reported`, `filtered_page_keeps_has_more_and_new_state`.

## 13. OpenAPI document (scope `server`)

- [x] 13.1 `compose()` from the route table; failing tests `module_paths_are_prefixed_and_tagged`, `component_collision_fails_with_both_owner_names`, `post_operation_has_idempotency_key_scopes_and_problem_responses`, `deprecated_route_is_flagged`, `protocol_routes_are_not_documented`, `instance_disabled_module_is_omitted_from_served_document`.
- [x] 13.2 Serve `GET /api/openapi.json` and add `stube openapi`; failing tests `openapi_json_is_served_anonymously_as_3_1`, `cli_document_has_version_0_0_0_dev`, `cli_equals_served_with_all_enabled_except_version`, `generation_is_byte_identical_twice`, `cli_runs_without_database_or_config`.
- [x] 13.3 Add `make openapi`, commit `server/openapi.json`; `make openapi && git diff --exit-code server/openapi.json` passes; bumping the crate version alone leaves the file unchanged.

## 14. Dart generator: fixtures and models (scope `sdk`)

- [x] 14.1 Test-only crate `stube-openapi-fixtures` writing `clients/tools/stube_api_gen/test/fixtures/utoipa.json`; failing test `fixture_is_up_to_date` (diff against committed file).
- [x] 14.2 Create `clients/tools/stube_api_gen`; model emission for the supported shapes; golden tests `nullable_ref_oneof_golden`, `externally_tagged_enum_golden`, `internally_tagged_enum_golden`, `nullable_primitive_golden`, `string_enum_golden`, and `rejects_unsupported_construct_with_json_pointer`.

## 15. Dart generator: operations (scope `sdk`)

- [x] 15.1 Operation emission (one file per tag, `ifMatch` argument, ETag on models, page streams for `{items, next_cursor}`); golden test `operations_golden` on a fixture with GET list, POST and PATCH.

## 16. stube_api runtime (scope `sdk`)

- [x] 16.1 `clients/packages/stube_api` runtime with fake `http.Client`; failing tests `problem_json_becomes_stube_problem`, `non_problem_error_becomes_about_blank`, `retry_after_parsed`, `retry_after_dropped_connection_reuses_key`, `caller_key_is_sent_quoted`, `page_stream_follows_cursor_three_requests`, `stale_if_match_throws_412_problem`, `decodes_externally_tagged_enum_from_fixture`.

## 17. Client generation, stube_core switch, CI (scopes `sdk`, `ci`)

- [x] 17.1 Add `make api-client` and `make api-check` (temp-dir diff of document, fixture and client); regenerate `stube_api`; `make api-client` on a clean tree leaves `git status` clean.
- [x] 17.2 `stube_core` depends on `stube_api` and builds `ServerInfo` from the generated discovery model; failing test `discover_reports_version_and_files_module`; existing `server_info_test.dart` moved to the new entry point.
- [x] 17.3 Add `stube_api` and generator tests to `dart-check`, `api-check` to `check`, CI job `api` (SHA-pinned) to `ci.needs`; verify by pushing a branch with a hand-edited `server/openapi.json` and seeing `api` fail.
- [x] 17.4 Update `CLAUDE.md` Layout and Commands for `stube-gateway`, `stube_api`, `make api-client`.
- [x] 17.5 Run `make check` and the project `verify` skill for groups 1 to 17; both pass.

## 18. Membership check and identity verifiers (scope `server`)

Requires: identity group 2 ("Accounts, household settings and memberships storage"); identity group 14 ("Token verifier, revocation, introspection"); identity group 15 ("Personal access tokens and app passwords")

- [x] 18.1 Add the unconditional membership clause to `HouseholdBinding`; integration tests `removed_membership_token_is_401_invalid_token`, `removed_service_account_token_is_401`, `link_principal_skips_membership_check`, `principal_without_account_is_401`, `suspended_household_token_is_401`.
- [ ] 18.2 Register identity's `TokenVerifier` and `AppPasswordVerifier` in `stube` in place of `DenyAll`; test `identity_verifiers_are_registered`. Regenerate `server/openapi.json` and `stube_api` with `make api-client` if identity's routes changed the document.

## 19. Permission epoch for /changes (scope `server`)

Requires: authorization group 3 ("Tuple store, RLS and writes")

- [x] 19.1 Read the epoch from `Authz::acl_epoch` in `PgChanges::since`; integration test `sharing_an_object_invalidates_state_with_410`.
- [x] 19.2 `AuthzChangeFilter` (`visible` = `Authz::check(view)`, `was_visible` = `view` against the destroyed object's retained tuples); integration tests `changes_omit_ids_of_objects_the_member_cannot_view`, `changes_report_destroyed_id_only_to_former_viewers`.
- [x] 19.3 Give modules declaring `db` the change log as `ModuleCtx::changes()`, bound to their own collections (`<module>/…`), with `AuthzEpoch` from the host's engine; tests `changes_accessor_needs_db_capability`, `changes_are_bound_to_the_module`, `module_ctx_records_and_reads_its_own_changes`.

## 20. Household purge of gateway tables (scope `server`)

Requires: jobs-and-events group 13 ("Router and delivery lanes")

- [ ] 20.1 `dev.stube.core.household.deleted` subscriber deleting the household's rows from `core.idempotency_keys`, `core.change_counters` and `core.change_log` in an `InstanceTx`; failing test `household_deleted_event_purges_gateway_rows`.
- [ ] 20.2 Run `make check` and the project `verify` skill; both pass.

## 21. Limit requests without a valid credential separately (scope `server`)

Requires: api-gateway group 18 ("Membership check and identity verifiers (scope `server`)")

Someone scrolling fast through a month of 1,000 photos hits the per-IP limit after 60 requests, because it counts valid and refused requests alike.

- [x] 21.1 Add `TokenVerifier::check_signature` and implement it in identity; tests `forged_tokens_never_reach_the_database`, `a_signature_tells_expired_and_signed_tokens_of_this_resource`, `personal_access_tokens_cost_a_lookup_on_the_api_only`.
- [x] 21.2 Add `ip_unauthenticated` with its lookup reserve, charged by the authentication layer and by `ip_limited` for MCP, and raise the other limits (§7); tests `forged_tokens_do_not_lock_out_valid_signed_ones`, `expired_tokens_cost_nothing`, `anonymous_and_unreadable_requests_are_counted`, `refused_credentials_never_lock_out_a_valid_one_beside_them`, `no_lookup_is_made_once_both_budgets_are_spent`, `self_authenticating_routes_share_the_unauthenticated_limit`, `four_people_scroll_a_thousand_photos_each_at_one_address`, `two_phones_back_up_while_another_person_scrolls_at_one_address`.
- [x] 21.3 Charge lookups before the check with at most eight in flight per address, and exempt credentials accepted lately (§7); tests `a_dead_cookie_does_not_disturb_a_valid_session_for_half_an_hour`, `an_accepted_credential_is_verified_every_time_and_loses_its_exemption`, `parallel_refused_lookups_stay_within_the_budget`, `a_valid_credential_seen_first_in_many_parallel_requests_is_served`, `lookups_that_time_out_stay_charged_and_given_up_ones_keep_their_turn`.
- [x] 21.4 Add `RouteMeta::counted_per_address` (module contract 1.11) and set it on share-link redemption; tests `a_valid_credential_does_not_lift_the_limit_of_a_route_counted_per_address`, `only_redemptions_are_counted_per_address`.
- [x] 21.5 Run the principal limit before the scope and household checks, and answer an outage at `/mcp` with 500; tests `requests_without_the_scope_count_for_their_principal`, `an_outage_is_500_and_not_a_bad_token`.
- [x] 21.6 Look up an access token only within the budget once its signature has passed, with a reserve of its own (§7); tests `revoked_signed_tokens_are_looked_up_within_the_budget_only`, `a_token_that_expires_while_exempt_costs_nothing`, `self_authenticating_routes_share_the_unauthenticated_limit`, `forged_tokens_never_reach_the_database`, `a_signature_tells_expired_and_signed_tokens_of_this_resource`.
- [x] 21.7 Settle a check that counts in a task of its own, keep the charge of failed checks, do not remember share-link tokens and pass on identity's own throttle (§7); tests `a_valid_credential_costs_nothing_when_its_request_is_given_up`, `repeated_outages_count_for_credentials_not_accepted_lately`, `a_token_revoked_during_parallel_use_loses_its_exemption`, `share_link_tokens_are_not_remembered`, `a_throttled_app_password_is_429_and_keeps_its_exemption`, `long_answers_of_self_authenticating_routes_hold_no_turn`, `the_least_recently_used_exemption_goes_first_at_capacity`.
- [x] 21.8 Read the signing keys once at a time and use the old ones for at most 120 s while that runs or fails (§7); tests `old_signing_keys_serve_for_a_bounded_time_during_an_outage`, `one_request_reads_the_signing_keys_while_others_use_the_old_ones`.
- [x] 21.9 Refund only what has not drained of a check's own charge (§7); tests `a_slow_accepted_check_leaves_a_later_charge_alone`, `a_half_drained_charge_gives_back_its_other_half`, `a_refund_moves_the_open_charges_behind_it`, `overlapping_accepted_checks_give_back_exactly_their_own_charges`.
