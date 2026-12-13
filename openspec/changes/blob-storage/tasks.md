# Tasks

Each numbered group is one PR of under ~500 changed lines. This is change 7, and changes 1–6 land before it starts, so no group carries a `Requires:` line. Test names are the failing tests written first. Integration tests run against the `stube-db` Postgres test harness and a temporary-directory backend. Race tests use two connections and barriers.

## 1. Contract types in stube-sdk

- [x] 1.1 Add `stube_sdk::blobs::BlobHash` with hex `FromStr`/`Display`; prove with failing tests `blob_hash_round_trips_lowercase_hex` and `blob_hash_rejects_uppercase_short_and_non_hex`
- [x] 1.2 Add `ByteRange` and `resolve(size)`; prove with `byte_range_resolves_suffix_open_and_bounded` and `byte_range_beyond_size_is_unsatisfiable`
- [x] 1.3 Add `BlobMeta`, `BlobRead`, `ByteStream`, `PutReceipt`, `Grant`, `BlobError` (all `#[non_exhaustive]`) and `From<BlobError> for Problem` per the Problem types table; prove with `blob_error_maps_to_problem_type_and_status` (table-driven over every variant)
- [x] 1.4 Add the `Blobs` trait (`BoxFuture`) and `ModuleCtx::blobs()` gated by the `blobs` capability, plus the WIT sketch `stube:core/blobs` in the crate docs; prove with `blobs_accessor_errors_without_declared_capability` and `module_ctx_blobs_handle_is_bound_to_module_id`

## 2. stube-blobs crate, config and backends

- [x] 2.1 Create `server/crates/stube-blobs` (dep `object_store` with `aws-base` and `ring`; `blake3` and `sha2` arrive with 4.1, which first uses them) and wire it into the `core` pseudo-module; verify `cargo build -p stube` succeeds
- [x] 2.2 Register and parse `[blobs]`, with sizes, durations and `_FILE` secrets; prove with `config_rejects_s3_without_bucket_naming_blobs_s3_bucket`, `unknown_key_in_blobs_section_fails_startup` and `config_defaults_match_design`
- [x] 2.3 Build the backend and run the startup probe; prove with `startup_fails_when_local_path_not_writable` and `startup_probe_writes_readme_and_removes_probe_object`
- [x] 2.4 Implement `object_key(household, hash)`; prove with `object_key_uses_two_level_fanout_under_household`

## 3. Schema and RLS

- [x] 3.1 Add the forward-only migration `0001_blobs.sql` (seven tables and indexes, RLS through `core.enable_tenant_isolation` and `core.enable_instance_scope` only); prove with core-foundation's startup policy check passing, and with `blob_migration_contains_no_current_setting_call`
- [x] 3.2 Prove isolation with `blob_rows_of_other_household_are_invisible_under_rls` (all seven tables) and `instance_scope_sees_blob_rows_only_in_instance_tx`
- [x] 3.3 Prove the FK guard with `deleting_referenced_blob_row_is_rejected_by_fk`

## 4. Staging, atomic reservation and commit

- [x] 4.1 Implement the staged streaming write with BLAKE3 and SHA-256 hashing and a bounded buffer; prove with `staged_write_hashes_match_reference_implementations` and `staged_write_never_buffers_more_than_1_mib`
- [x] 4.2 Implement the atomic household-then-account reservation, upserting missing `core.storage_usage` rows in the `HouseholdTx` (instance scope may not insert); prove with `parallel_reservations_at_the_limit_admit_exactly_one` and `reservation_failure_rolls_back_household_part`
- [x] 4.3 Implement the decide, publish and finish commit (pending row, publish outside the lock, flip to present, claim, charge); prove with `same_bytes_twice_in_household_store_one_object`, `same_bytes_in_two_households_store_two_objects` and `commit_holds_no_lock_or_transaction_while_publishing`
- [x] 4.4 Implement healing and dedup with a `head` check; prove with `commit_rewrites_corrupt_blob_and_marks_present` and `dedup_with_missing_object_rewrites_it`
- [x] 4.5 Implement `Blobs::put` returning a `PutReceipt`; prove with `put_with_wrong_expected_hash_fails_digest_mismatch_and_stores_nothing`
- [x] 4.6 Register the `Blobs` implementation with the server, one handle bound to each module id that declares the `blobs` capability; prove with `server_binds_blobs_handle_per_module_id`

## 5. Reference, release and charges

- [x] 5.1 Implement `reference` with `Grant::{Claim, Via, Receipt}`, the hint upsert and the charge insert; prove with `reference_with_claim_succeeds_in_callers_transaction`, `reference_via_viewable_object_charges_acting_account`, `reference_with_denied_grant_is_not_found` and `reference_twice_keeps_one_row_with_latest_hint`
- [x] 5.2 Enforce the module boundary and receipt provenance; prove with `reference_and_read_with_foreign_module_owner_fail_foreign_owner` and `receipt_from_other_module_handle_is_rejected`
- [x] 5.3 Implement `release` with ordered `FOR UPDATE` and charge removal; prove with `concurrent_release_of_last_two_references_marks_blob_unreferenced`, `release_drops_charge_only_when_account_has_no_ref_or_claim` and `release_rolled_back_with_caller_transaction_keeps_reference`
- [x] 5.4 Prove the member oracle is closed with `dedup_upload_charges_uploader_like_new_content` and `reference_grant_checks_are_constant_count`

## 6. Blob read endpoint and trait read

- [x] 6.1 Implement `Blobs::read` and `GET`/`HEAD /api/v1/blobs/{blake3}?via=` (`streaming`, `extra_scopes: [core:read]`, OpenAPI); prove with `get_blob_via_viewable_owner_returns_bytes_etag_and_stube_blake3`, `get_blob_without_view_on_via_is_404_identical_to_unknown_hash`, `claim_alone_does_not_allow_read` and `via_of_disabled_module_is_404`
- [x] 6.2 Add Range and If-Range handling; prove with `range_request_returns_206_with_content_range`, `unsatisfiable_range_returns_416_range_not_satisfiable` and `multiple_ranges_return_full_200`
- [x] 6.3 Add conditional and digest headers; prove with `if_none_match_returns_304` and `want_repr_digest_adds_sha256_repr_digest`
- [x] 6.4 Add full-read verification with the last chunk held back; prove with `full_read_of_altered_object_aborts_before_last_byte_and_marks_corrupt` and `slow_reader_keeps_server_buffer_bounded`
- [x] 6.5 Return 500 `blobs:blob-corrupted` for corrupt blobs; prove with `reading_corrupt_blob_returns_500_blob_corrupted`

## 7. Check before upload

- [x] 7.1 Implement `POST /api/v1/blobs/check` with the own-charges rule, claim extension only for referenced blobs, and the 1000-hash limit; prove with `check_reports_present_only_for_own_refs_or_claims`, `check_reports_shared_but_unreferenced_hash_absent`, `check_reports_other_households_hash_absent`, `repeated_check_does_not_extend_claim_on_unreferenced_blob` and `check_with_1001_hashes_is_400_validation`
- [x] 7.2 Prove idempotent retry through the gateway layer with `check_retried_with_same_idempotency_key_replays_without_extending_claims`

## 8. Resumable uploads: creation, offset, limits, cancel

- [x] 8.1 Implement `OPTIONS` and `POST /api/v1/uploads` (empty and complete bodies, `RouteMeta { streaming, idempotency: None, body_limit: max_upload_size, extra_scopes: [core:write] }`, `Upload-Draft-Interop-Version: 11`); prove with `create_empty_upload_returns_201_location_offset_and_limit`, `create_complete_upload_returns_blob_result_without_repr_digest`, `create_without_core_write_is_403` and `create_without_household_is_403_household_required`
- [x] 8.2 Implement native creation idempotency; prove with `create_retried_with_same_idempotency_key_returns_same_location` and `completed_single_request_retry_replays_completion`
- [x] 8.3 Implement HEAD offset retrieval with owner-only access; prove with `head_reports_durable_offset_and_no_store` and `head_by_other_account_is_404`
- [x] 8.4 Implement the `max-size` (413) and length-consistency checks; prove with `create_over_max_size_is_413` and `create_complete_with_mismatched_length_is_400_with_upload_complete_false` (the append-side proof moves to 9.1, where `PATCH` exists)
- [x] 8.5 Implement DELETE cancellation; prove with `cancel_removes_staging_releases_reservation_and_then_404` and `cancel_by_other_account_is_404`

## 9. Resumable uploads: append and digests

- [x] 9.1 Implement PATCH append with the offset check and the per-upload mutex; prove with `append_advances_offset`, `append_with_wrong_offset_is_409_with_expected_and_provided_offset`, `concurrent_append_is_409_conflict`, `append_with_wrong_media_type_is_415` and the length check `append_past_declared_length_is_400_with_upload_complete_false`
- [x] 9.2 Make offsets durable and recover after a crash; prove with `staged_bytes_beyond_recorded_offset_are_truncated_on_next_access` and `upload_resumed_after_restart_has_correct_blake3`
- [x] 9.3 Implement the `Stube-Blake3`, `Repr-Digest` and per-request `Content-Digest` checks; prove with `completion_with_mismatching_blake3_fails_upload_400_digest_mismatch`, `content_digest_mismatch_keeps_previous_offset` and `unsupported_digest_algorithm_is_ignored`
- [x] 9.4 Implement append idempotency; prove with `append_retried_with_same_idempotency_key_replays_without_appending`

## 10. Resumable uploads: completion and quotas

- [x] 10.1 Implement completion through the commit path, the `committing` state and the completed-upload rules; prove with `repeat_completion_replays_201`, `append_after_completion_is_409_upload_completed` and `head_during_committing_reports_incomplete`
- [x] 10.2 Enforce quotas on creation and append (household, account, instance staging); prove with `create_over_household_quota_is_507_scope_household`, `append_over_account_quota_is_507_and_offset_unchanged` and `staging_space_below_reservation_is_507_scope_instance`
- [x] 10.3 Emit `dev.stube.core.upload.completed` in the finish transaction; prove with `completion_writes_upload_completed_outbox_event`
- [x] 10.4 Prove the MCP surface excludes uploads with `mcp_tool_list_contains_no_upload_tools`

## 11. Garbage collection and upload expiry

- [ ] 11.1 Implement the `core.blobs.gc` instance job (`InstanceTx`), which skips `pending` rows and requires grace and no unexpired claim; prove with `gc_deletes_blob_unreferenced_beyond_grace_and_credits_all_charges` and `gc_keeps_blob_within_grace_or_with_unexpired_claim`
- [ ] 11.2 Prove the race handling with `gc_and_concurrent_reference_never_leave_reference_without_object`, `upload_commit_during_gc_leaves_object_and_row` and `gc_never_selects_pending_blob`
- [ ] 11.3 Implement the `core.blobs.expire-uploads` instance job (expiry, `committing` recovery through the commit path in a `HouseholdTx` per household, purge of terminal uploads, expiry of claims with charge adjustment); prove with `idle_upload_expires_releases_reservation_and_head_is_404`, `committing_upload_resumes_from_staging_after_crash` and `expired_claim_drops_charge_without_reference`; this job is also where a `committing` upload left by a failed append/completion is resumed or failed, and where a reservation held by a crash between reserving and recording an offset is reconciled

## 12. Scrubbing and orphan cleanup

- [ ] 12.1 Implement the `core.blobs.scrub` re-hash with a rate limit and the `last_verified_at` guard; prove with `scrub_marks_flipped_byte_corrupt_and_emits_blob_corrupted`, `scrub_marks_missing_object_missing` and `scrub_result_is_discarded_when_heal_finished_meanwhile`
- [ ] 12.2 Add orphan deletion under the advisory lock with a row and age re-check, plus counter and hint reconciliation (missing usage rows are inserted in a `HouseholdTx`); prove with `scrub_deletes_orphan_object_older_than_grace`, `upload_between_orphan_listing_and_delete_keeps_object` and `scrub_repairs_missing_unreferenced_since_hint`

## 13. Recovery manifest

- [ ] 13.1 Implement the `core.blobs.manifest` job (`manifest.jsonl`, `household.json`, atomic replace, debounced enqueue, sanitized hints); prove with `manifest_lists_each_blob_with_owner_and_hint`, `manifest_sanitizes_dotdot_and_absolute_hints` and `interrupted_manifest_write_leaves_previous_manifest_intact`
- [ ] 13.2 Write `v1/README.txt` with the recovery recipe; prove with `readme_recipe_recovers_files_from_fixture_store_inside_target_dir` (runs the documented recipe, including a `..` hint, in a temporary directory)

## 14. Quotas, usage API and MCP tool

- [x] 14.1 Implement `GET /api/v1/storage/usage` (household block only with `core/household#manage`), `GET /api/v1/storage/quotas` and `PUT`/`DELETE /api/v1/storage/quotas/accounts/{account_id}` (`extra_scopes: [core:admin]`, `Authz::check(manage)`); prove with `member_cannot_set_own_account_quota_403`, `quota_for_non_member_is_404`, `account_quota_put_and_delete_retried_with_same_idempotency_key_replay`, `usage_hides_household_totals_without_manage` and `usage_reports_household_totals_for_manager`
- [x] 14.2 Implement `PUT`/`DELETE /api/v1/admin/households/{household_id}/quota` (`extra_scopes: [instance:admin]`, step-up), writing through a `HouseholdTx` for the target household because instance scope may not insert; prove with `instance_admin_sets_household_quota`, `admin_without_instance_admin_scope_is_403` and `household_quota_put_and_delete_retried_with_same_idempotency_key_replay`
- [ ] 14.3 Add the MCP tool `core_storage_usage` (`ToolSpec` with `extra_scopes: [core:read]`) sharing the REST service function, with a `ParityCase`; prove with `storage_usage_rest_and_mcp_return_identical_json` and `storage_usage_without_core_read_fails_on_both_paths`

## 15. Household, membership and module lifecycle

- [ ] 15.1 Subscribe to `dev.stube.core.household.deleted` by only enqueueing the deduplicated instance job `core.blobs.purge-household`, and implement the job's household mode (one transaction per batch, resumable cursor); prove with `household_deleted_delivery_only_enqueues_deduplicated_purge_job`, `household_deleted_purges_objects_staging_and_rows`, `household_purge_rerun_is_noop` and `household_purge_leaves_other_household_untouched`
- [ ] 15.2 Subscribe to `dev.stube.core.membership.removed` and move charges to the household owner; prove with `member_removal_moves_charges_to_owner_once`, `member_removal_cancels_open_uploads_and_drops_claims` and `membership_removed_redelivered_is_idempotent`
- [ ] 15.3 Subscribe to `dev.stube.core.module.purged` by enqueueing `core.blobs.purge-household` in module mode, which releases that module's references in batched transactions; prove with `module_purged_delivery_only_enqueues_purge_job` and `module_purge_releases_only_that_modules_references`

## 16. OpenAPI and Dart client

- [ ] 16.1 Regenerate the OpenAPI document and the Dart API client, declaring each new route's path parameters, its success and not-found responses, and the upload headers and `application/partial-upload` body the append client sends (review findings on `/uploads/{upload_id}`); prove with `make api-check` (the committed document, fixture and Dart client match the routes) and with `dart analyze` passing cleanly
- [x] 16.1a Type `POST /api/v1/blobs/check` (`checkBlobs`) in the OpenAPI document and the Dart client, which carried no request body or `200` schema: `BlobCheckRequest` (`hashes` required, at most 1000, each matching `^[0-9a-f]{64}$`), `BlobCheckResponse` (`present` and `absent` required, in request order) and `BlobPresent` (`blake3`, `expires_at` as a date-time), under names that do not collide with `stube-authz`'s `CheckRequest` and `CheckResponse`; responses `200`, `400` (`validation`: more than 1000 hashes or a malformed hash), `401` and `403` (needs `core:write`; only the caller's own references and live claims count). The wire JSON, handler, validation, scopes and SQL are unchanged. Prove with the unit tests `check_operation_declares_typed_request_and_response` and `check_wire_shape_is_unchanged` in `stube-blobs`, the Dart test `clients/packages/stube_api/test/blobs_check_test.dart`, the existing `cargo test -p stube --test blobs check`, and `make api-check`
- [x] 16.1b Guard the Dart generator (`clients/tools/stube_api_gen`) against dropping operations silently. Generation fails with an `UnsupportedSchema` naming the JSON pointer when an operation, in any method of its path item, has a method the generator does not emit (anything but get, post, put, patch and delete), a request body without `application/json` or `application/activity+json` media, or a header parameter (operation or path level) the client does not supply: `Idempotency-Key` on a post, put, patch or delete, and `If-Match` on a non-GET operation whose response declares an `ETag` (one shared rule with the emitter). An explicit table, `generatorExceptions` in `lib/src/exceptions.dart`, lists the operations that may have such a gap, with a reason; an entry for an operation that is gone or lacks the gap also fails, as does one whose id is shared by several operations, so the list stays honest; a `$ref` or cookie parameter and a request body that is a `$ref` or has JSON media without a schema fail unconditionally. It is seeded with HEAD `headFile`, `headBlob` and `headUpload`, OPTIONS `uploadOptions`, `updateNode` (If-Match without an ETag response), and the `Range` and `If-Range` headers of `getAssetMotion` and `getAssetOriginal`; the generated output and every public signature stay unchanged. Prove with the generator tests `unexcepted_head_operation_fails_generation`, `non_json_request_body_fails_generation`, `unsupported_header_parameter_fails_generation`, `excepted_operation_keeps_current_output`, `stale_exception_fails_generation`, `a_get_declaring_if_match_fails_generation`, `a_patch_declaring_if_match_without_an_etag_response_fails_generation`, `a_patch_declaring_if_match_with_an_etag_response_emits_if_match`, `idempotency_key_is_supported_only_on_unsafe_methods`, `a_parameter_given_as_ref_fails_generation`, `a_cookie_parameter_fails_generation`, `a_json_request_body_without_a_schema_fails_generation`, `a_request_body_given_as_ref_fails_generation`, `an_exception_matching_two_operations_is_ambiguous` and the current-spec test `the current spec generates exactly the checked-in client`, run with `dart test` in `clients/tools/stube_api_gen`
- [x] 16.1c Declare `createUpload`, `uploadOptions`, `headUpload` and `cancelUpload` in OpenAPI as their handlers behave: the `upload_id` path parameter on `/uploads/{upload_id}`, the creation headers (`Upload-Length`, `Upload-Complete`, `Stube-Blake3`, `Repr-Digest`, `Idempotency-Key`, `Upload-Draft-Interop-Version`), each success status with its response headers (create `201` without a body schema, so the generated `createUpload` stays `Future<void>`; options `200`; head and cancel `204`) and the problem responses they return; `createUpload` is recorded in the generator's exceptions table because the client sends none of those headers. Prove with the unit test `upload_operations_declare_path_parameter_headers_and_statuses` in `stube-blobs`, the generator's strict current-spec test and `make api-check`. 16.1 stays open: the append operation, the completion body and the `getBlob`/`headBlob` path parameter are not declared yet
- [x] 16.1d Teach the Dart generator guard (`clients/tools/stube_api_gen`) about an operation with several success responses whose bodies differ (the gap kind `mixedSuccessResponses`, one predicate shared by the guard and the emitter): generation fails unless the operation is excepted, an excepted one keeps the type of its first success response unless its entry sets `voidReturn` (then the method returns nothing), a single typed success still types the method, and a stale entry fails. The table records `copyNode` (201/202) and `deleteTrashNode` (202/204), which already have such responses, with today's output unchanged. Prove with the generator tests `unexcepted_mixed_success_responses_fail_generation`, `excepted_mixed_success_responses_keep_a_void_return`, `excepted_mixed_success_responses_keep_the_first_type_by_default`, `a_single_typed_success_response_still_types_the_method`, `a_stale_mixed_success_exception_fails_generation` and the strict current-spec test
- [x] 16.1e Declare `appendUpload` in OpenAPI as the handler behaves: the `upload_id` path parameter, the headers (`Upload-Offset` required; `Upload-Complete`, `Stube-Blake3`, `Repr-Digest`, `Content-Digest`, `Idempotency-Key` and the interop header optional, since the handler reads an absent `Upload-Complete` as `?0`), a required `application/partial-upload` binary body, `201` with the new `BlobUploadCompletion` component (upload id, BLAKE3, base64 SHA-256, size, nullable media type, claim expiry), `204` with its offset headers and the problems it returns (400, 403, 404, 409, 413, 415, 422, 507); `appendUpload` is recorded in the generator's exceptions table with `voidReturn`, so its method keeps its signature. Prove with the unit test `append_operation_declares_partial_upload_body_and_completion` in `stube-blobs`, the Dart test `clients/packages/stube_api/test/blobs_upload_completion_test.dart` and `make api-check`. 16.1 stays open: `getBlob` and `headBlob` still lack their `blake3` path parameter
- [ ] 16.2 Add a resumable upload client to `clients/packages/stube_core`: create with an empty body, append in chunks, resume through HEAD after a 409 or a network error, send `Stube-Blake3` and `Repr-Digest`, and check first. Prove with the Dart tests `upload_resumes_from_server_offset_after_interruption` and `upload_skips_bytes_when_check_reports_present`, run against a fake server. No apps exist yet, so no app needs updating
- [x] 16.2a Add the authenticated request primitive the resumable upload client needs to `StubeClient` in `clients/packages/stube_api`: `send(method, path, {headers, body, contentLength})` sends one request with the bearer token from the `AuthHandler` or `bearerToken`, refuses a path that is not a server path with one leading `/` or that leaves the base URL's origin and a caller `authorization`, `cookie` or `host` header before any I/O, keeps the plain-HTTP token policy, follows no redirects, adds no `Idempotency-Key` and retries neither a `409` nor a network error, streams `body` once, returns every other status as a buffered response, and on a `401` refreshes (replaying only a body-less request once), starts step-up or signs out as `_request` does. Prove with the tests in `clients/packages/stube_api/test/stube_client_send_test.dart` (`send_carries_bearer_and_caller_headers_without_an_idempotency_key`, `send_refuses_an_absolute_or_cross_origin_path_before_any_request`, `send_refuses_authorization_cookie_and_host_headers`, `send_refuses_a_token_over_plain_http_to_a_non_loopback_host`, `send_does_not_follow_redirects`, `send_returns_a_409_without_retrying`, `send_does_not_retry_a_network_error`, `send_refreshes_and_replays_once_on_a_401_without_a_body`, `send_refreshes_but_does_not_replay_a_streamed_body_on_a_401`, `send_starts_step_up_and_throws`, `send_signs_out_after_a_second_401`, `send_streams_the_body_with_its_content_length`)

## 17. Verification

- [ ] 17.1 Run `make check` and the project `verify` skill; both pass
