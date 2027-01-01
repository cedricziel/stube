# Tasks

Each group is one PR of under ~500 changed lines. Database tests use the testcontainers support in `stube-db`. Every task starts by writing the named test and watching it fail. Dependencies on changes 1–4 are satisfied by the implementation order; only later changes get a `Requires:` line.

## 1. Contracts in stube-sdk

- [x] 1.1 Add contribution types `JobKind` and `RecurringJob`, plus `Jobs`, `JobHandler`, `JobOutcome`, `ErrorCode`, `JobCtx`, `EnqueueRequest` and `ScheduleRequest`. All are `#[non_exhaustive]` with builders and use `BoxFuture` (D2). Prove with failing tests `typed_handler_turns_bad_json_into_permanent_payload_invalid` and `error_code_rejects_free_text`.
- [x] 1.2 Add `EventType`, `EventSubscriber` (with `SubscriberScope`), `EventHandler`, `Events`, `NewEvent` and `EventEnvelope` (with `to_cloudevent_json` and `subjectversion`). Prove with failing test `envelope_serializes_to_cloudevents_1_0_with_household_extension`.
- [x] 1.3 Add `TypePattern` (`*` matches one segment, `**` is allowed only as the trailing segment). Prove with failing tests `star_matches_exactly_one_segment`, `double_star_only_valid_as_last_segment` and `pattern_rejects_uppercase`.
- [x] 1.4 Add the contribution validation hooks and `ModuleCtx::jobs()`/`events()` capability checks (R50). Prove with failing tests:
  - `job_kind_outside_module_prefix_rejected`
  - `priority_outside_minus1_to_1_rejected`
  - `instance_subscriber_only_for_core_module`
  - `events_without_capability_errors`

## 2. Job schema

- [x] 2.1 Create `server/crates/stube-jobs` and wire it into the workspace and `stube`. Add migration `0001_jobs.sql` per D1, using `core.enable_tenant_isolation` and `core.enable_instance_scope` with no hand-written policy. Prove with failing tests:
  - `startup_rls_check_accepts_jobs_tables`
  - `household_tx_sees_only_its_jobs`
  - `household_tx_never_sees_instance_jobs`
  - `instance_tx_sees_jobs_of_all_households`
  - `instance_tx_after_household_tx_on_same_connection_claims_without_error`

## 3. Enqueue, dedup and fairness

- [x] 3.1 Add the kind registry and `Jobs::enqueue` in the caller's `HouseholdTx`, plus `enqueue_instance` (D3). Prove with failing tests:
  - `enqueue_is_visible_only_after_commit`
  - `enqueue_rolled_back_leaves_no_job`
  - `enqueue_unknown_kind_fails`
  - `enqueue_for_disabled_module_fails_module_disabled`
- [x] 3.2 Add dedup against `scheduled` and `pending` only. Prove with failing tests `duplicate_dedup_key_returns_existing_id_while_pending`, `running_job_does_not_block_reenqueue` and `dedup_key_reusable_after_success`.
- [x] 3.2b Start a job that was asked for again only after that transaction ended (D3). Prove with failing tests `a_job_asked_for_again_starts_after_that_transaction_ends` and `a_job_that_waits_for_its_enqueuer_can_be_cancelled`; `a_request_behind_a_claimed_job_that_still_waits_adds_a_new_job` and `an_enqueue_that_waited_for_a_claim_a_cancel_or_a_finish_adds_a_new_job` guard the requests that come later.
- [x] 3.3 Add fair `vstart` per bucket (D4), with no clock table. Prove with failing tests:
  - `idle_household_job_claimed_after_at_most_one_backlog_job`
  - `simultaneous_bursts_alternate_households`
  - `priority_one_overtakes_own_backlog`
  - `priority_spam_still_serves_other_household_within_three_claims`
  - `duplicate_noop_does_not_shift_vstart`
  - `cancelled_backlog_does_not_penalise_next_job`
  - `enqueue_uses_index_probes_not_scans` (EXPLAIN on 100k pending rows)
- [x] 3.4 Add `run_at` → `scheduled` and the promotion loop. Prove with failing test `delayed_job_not_claimable_before_run_at_and_claimable_within_2s_after`.

## 4. Claim, leases and fencing

- [x] 4.1 Add the claim query with `SKIP LOCKED`, the known-kind filter and the disabled-module skip (D5). Prove with failing tests:
  - `two_workers_racing_one_job_only_one_wins` (16 concurrent claimers, 1 job)
  - `worker_does_not_claim_kind_without_handler`
  - `jobs_of_disabled_module_stay_pending_and_run_after_reenable`
- [x] 4.2 Add the run loop with permits, heartbeats and `claim_token` fencing, plus `complete_in`. Prove with failing tests:
  - `heartbeat_keeps_long_job_leased`
  - `stale_attempt_cannot_complete_job_reclaimed_by_same_process`
  - `complete_in_commits_result_and_success_atomically`
  - `complete_in_after_lost_lease_rolls_back_handler_tx`
  - `heartbeat_update_is_hot` (`n_tup_hot_upd` grows)
- [x] 4.3 Add the reaper. Prove with failing test `expired_lease_reschedules_with_attempt_counted_and_code_lease_expired`.
- [x] 4.4 Make the reaper and the failure path handle each job in its own transaction: a host-minted `HouseholdTx` for household jobs (dead-letter publish included once 11.3 lands), an `InstanceTx` for instance jobs. Prove with failing tests `one_failing_reap_does_not_block_other_19` and `reap_errors_counted`.

## 5. Retries, dead letters, cancellation, prune

- [x] 5.1 Add backoff with jitter and error codes. Prove with property test `backoff_delay_within_half_to_full_of_capped_exponential` and DB tests `third_failure_scheduled_20_to_40s_later` and `handler_message_never_stored_only_code`.
- [x] 5.2 Add the `dead` state and permanent failures; the `dead-lettered` event is added in 11.3. Prove with failing tests `tenth_failure_moves_job_to_dead`, `permanent_failure_skips_retries` and `invalid_payload_dead_after_one_attempt`.
- [x] 5.3 Add cancellation and the outcome rules (D5). Prove with failing tests `cancel_pending_job_never_runs`, `cancel_running_job_ends_cancelled_at_a_heartbeat` and `done_racing_cancel_stays_succeeded`.
- [x] 5.4 Add the prune job `core.prune`, deleting in batches of 1,000. Prove with failing tests `prune_deletes_succeeded_after_7d_and_dead_after_30d` and `prune_never_deletes_more_than_1000_rows_per_tx`.
- [x] 5.5 Add metrics `stube_jobs`, `stube_job_runs_total` and `stube_job_claim_latency_seconds`. Prove with failing test `job_run_increments_runs_total_with_outcome_label`.

## 6. Recurring jobs

- [x] 6.1 Add `core.job_schedules`, `upsert_schedule`/`delete_schedule`, and the startup upsert of `RecurringJob` contributions. Prove with failing test `module_declared_schedule_upserted_once_across_restarts`.
- [x] 6.1a Call the startup upsert from `stube serve`, after the modules started and before the job loops run. Until this task the server never registered a declared `RecurringJob`, so none ran. Prove with failing test `ready_server_registered_the_declared_recurring_jobs`.
- [x] 6.2 Add the schedule loop with `croner` + `jiff`. Prove with failing tests `occurrence_enqueued_once_with_three_processes`, `missed_occurrences_coalesce_into_one_run` and `berlin_0300_schedule_fires_at_local_time_across_dst`.
- [x] 6.3 Add per-household fan-out that skips households with the module disabled. Prove with failing test `per_household_schedule_skips_disabled_households`.

## 7. Worker processes and shutdown

- [x] 7.1 Add the `[jobs]` config section (D11) and make the server's claim loops skip `run_in = "worker"` queues. Prove with failing tests `server_does_not_claim_worker_queues` and `unknown_jobs_key_fails_startup`.
- [x] 7.2 Add the `stube worker --queues` subcommand: admin listener only, and it refuses to start on pending migrations. Prove with failing test `worker_claims_only_named_queues` and CLI test `worker_requires_queues_argument`.
- [x] 7.3 Add graceful shutdown (D5). Prove with failing tests `sigterm_returns_unfinished_job_to_pending_with_attempt_restored` and `handler_finishing_within_grace_completes_normally`.

## 8. Household job admin REST

- [x] 8.1 Add the service functions and `GET /api/v1/jobs` and `GET /api/v1/jobs/{id}` with sealed cursors and `RouteMeta` `extra_scopes: [core:admin]` (D6). Prove with failing tests:
  - `admin_lists_only_own_household_dead_jobs_without_payload`
  - `member_list_is_403_forbidden`
  - `token_without_household_is_403_household_required`
  - `other_household_job_is_404_not_found`
  - `member_get_is_403_without_core_admin_scope`
  - `cursor_from_other_filter_rejected`
  - `household_job_listing_indexes_match_filter_and_order`
- [x] 8.2 Add `POST …/retry` and `…/cancel` with `Idempotency: Replay`. Prove with failing tests:
  - `retry_dead_job_resets_attempts`
  - `retry_running_job_is_409_conflict`
  - `retry_replayed_with_same_idempotency_key_returns_first_response`
  - `cancel_replayed_with_same_idempotency_key_returns_first_response`
  - `member_cancel_is_403_without_core_admin_scope_and_job_unchanged`
  - `retry_deduplication_conflict_is_409_and_keeps_jobs_unchanged`
  - `retry_conflicts_when_newer_same_key_is_running`
  - `retry_conflicts_with_older_scheduled_same_key_and_keeps_jobs_unchanged`
  - `retry_conflicts_with_older_pending_same_key_and_keeps_jobs_unchanged`
  - `retry_denied_for_member_leaves_job_metadata_unchanged`
  - `newer_running_retry_keeps_newer_work_when_older_duplicate_is_scheduled`
  - `newer_retry_requests_cancellation_of_older_running_duplicate`
  - `concurrent_same_key_retry_finalizers_do_not_deadlock`
  - `rest_retry_and_runner_finalization_do_not_conflict_on_dedup_key` (REST acquires the key lock first; runner-first conflict is covered by the older-scheduled duplicate test)
  - `retry_locks_dedup_key_before_reloading_a_changed_target`
  - `retry_locks_dedup_key_before_reloading_a_running_target`
  - `keyed_enqueue_waits_for_retry_dedup_lock`
  - `retry_rolls_back_when_replay_record_cannot_be_stored`
  - `administrative_retry_notifies_the_job_queue_after_commit`
  - `admin_can_manage_legacy_job_with_bc_run_at`

## 9. Instance job admin REST and client

- [x] 9.1 Add the `/api/v1/admin/jobs…` endpoints with `instance:admin` and step-up on mutations. Prove with failing tests:
  - `instance_admin_sees_all_households_without_payload`
  - `household_owner_on_instance_endpoint_is_403`
  - `stale_auth_time_retry_is_401_step_up_required`
  - `instance_retry_idempotent`
  - `instance_cancel_idempotent`
- [x] 9.2 Regenerate `server/openapi.json` and the Dart client (`make openapi api-client`) and update `stube_core` if affected. Verify that `make api-check` passes.

## 10. Job admin MCP tools

Requires: mcp-host group 5 ("Tool pipeline"); mcp-host group 6 ("Core tools and parity harness"); mcp-host group 9 ("Confirmation of destructive tools"); mcp-host group 10 ("Idempotency over MCP")

- [ ] 10.1 Add `core_list_jobs`, `core_get_job`, `core_retry_job` and `core_cancel_job` as `ToolSpec`s with `extra_scopes: [core:admin]`, annotations and `ParityCase`s, plus a reasoned parity exemption for the instance-admin routes. Prove with failing tests:
  - `parity_list_get_retry_cancel_match_rest`
  - `mcp_retry_by_member_returns_not_found_problem`
  - `mcp_retry_without_core_admin_is_forbidden`
  - `mcp_retry_replayed_with_same_key_runs_once`
  - `core_cancel_job_requires_confirmation`

## 11. Event outbox

- [x] 11.1 Add migration `0003_events.sql` with the events, subscriptions and lanes tables and the RLS helpers. Prove with failing tests `household_tx_sees_only_its_events`, `household_tx_sees_only_its_lanes` and `household_tx_cannot_read_event_subscriptions`.
- [x] 11.2 Add `Events::publish` with validation, `subjectversion` and transactional `pg_notify`. Prove with failing tests:
  - `rolled_back_publish_leaves_no_event`
  - `publish_rejects_foreign_module_type`
  - `publish_rejects_undeclared_type`
  - `notify_arrives_only_after_commit`
- [x] 11.3 Make dead-lettering publish `dev.stube.core.job.dead-lettered` through `CoreModule`. Prove with failing test `dead_job_publishes_dead_lettered_event_in_same_tx`.

## 12. Sequencer

- [x] 12.1 Add the sequencer with `pg_try_advisory_xact_lock` per transaction (D7). Prove with failing tests:
  - `lower_txid_committing_later_gets_lower_position_and_is_not_overtaken`
  - `two_processes_never_commit_interleaved_positions`
  - `leader_connection_drop_discards_its_positions_and_new_leader_continues`
  - `consumers_skip_sequence_gaps`
- [x] 12.2 Add `stube_events_sequencer_lag_seconds`. Prove with failing test `open_writing_tx_raises_sequencer_lag`.
- [x] 12.3 Assign the dense per-household `household_position` and maintain `core.event_household_heads` in the sequencing transaction (D7). Prove with failing tests `household_positions_are_dense_per_household` and `other_household_commits_do_not_advance_household_head`.
- [x] 12.4 Warn in the log when events wait for more than 60 s, and explain it to operators in `docs/operations/late-updates.md`. Prove with failing tests `warns_after_the_limit`, `repeats_every_ten_minutes_and_says_when_it_is_over` and `the_log_says_that_events_wait_and_go_on`; `says_nothing_in_normal_running` guards the rest.

## 13. Router and delivery lanes

- [x] 13.1 Add subscription registration with the 60 s `last_seen_at` refresh and the router that fills lanes. Prove with failing tests `new_subscriber_starts_at_head`, `router_creates_lane_per_household_with_matching_events` and `last_seen_refreshed_while_running`.
- [x] 13.2 Add the lane loop: claim, delivery in the handler's transaction, and the fenced advance (D7). Prove with failing tests:
  - `cursor_advances_in_handler_tx`
  - `lost_lane_lease_rolls_back_handler_writes`
  - `lease_renewed_per_event_for_long_backlog`
  - `create_handled_before_rename`
- [x] 13.3 Add LISTEN wakeup with a 1 s poll and reconnect. Prove with failing tests `event_delivered_within_1s` and `delivery_survives_dropped_listen_connection_within_5s`.
- [x] 13.4 Add the disabled-module skip and core lifecycle passthrough. Prove with failing tests `disabled_module_subscriber_not_called` `lifecycle_event_reaches_disabled_module_subscriber` and `module_enabled_event_reaches_reenabled_module_subscriber`.

## 14. Lane failures

- [ ] 14.1 Add backoff and dead-lettering after 8 attempts or 10 min into `core.event-redeliver`, with its handler. Prove with failing tests:
  - `poison_event_in_household_a_does_not_delay_household_b`
  - `eighth_failure_creates_dead_redeliver_job_and_advances_lane`
  - `ten_minute_budget_dead_letters_early`
  - `retrying_redeliver_job_calls_subscriber_again`
- [ ] 14.2 Add metrics `stube_event_lane_lag` and `stube_event_lanes_failing`. Prove with failing test `lane_lag_reported_as_target_minus_position`.
- [ ] 14.3 Make instance-scope lanes never dead-letter: backoff capped at 15 min and `stube_event_lanes_stuck` after 1 h (R69). Prove with failing tests `instance_lane_never_creates_redeliver_job`, `instance_lane_backoff_capped_at_15_min` and `instance_lane_stuck_metric_after_1h` (paused clock).

## 15. Retention and purges

- [ ] 15.1 Add `core.events.prune` with `retention`/`max_retention`, batches of 1,000, and the lifecycle-event exemption (D7). Prove with failing tests:
  - `prune_deletes_events_past_retention_behind_all_lanes`
  - `lagging_lane_keeps_events_until_max_retention`
  - `household_deleted_event_kept_past_max_retention_until_all_lanes_pass`
  - `stale_subscriber_stops_blocking_after_a_day`
  - `dropped_events_counted`
- [ ] 15.2 Add the instance-scope subscribers `core.jobs-household-purge` and `core.jobs-module-purge`, which hand off to deduplicated instance jobs that work in batches (D9, R69). Prove with failing tests:
  - `purge_delivery_enqueues_one_deduplicated_job_on_redelivery`
  - `household_deleted_cancels_household_jobs_and_schedules`
  - `household_deleted_keeps_instance_purge_jobs`
  - `household_deleted_keeps_its_events_for_lagging_subscribers`
  - `household_row_hard_delete_keeps_events`
  - `module_purged_deletes_only_that_modules_jobs`

  Done so far: the module half, which is a function the module purge calls (`remove_module_jobs`) and the lane subscriber `core.jobs-module-purge`, with no instance job (D9). Proved by `module_purged_deletes_only_that_modules_jobs`, `module_purge_asks_running_jobs_to_stop_and_keeps_them`, `a_dedup_key_used_before_a_purge_starts_a_new_job_after_it`, `module_purged_moves_only_that_modules_lanes`, `a_delivery_that_waited_for_a_purge_skips_the_module_it_turned_off`, `a_backfill_page_that_waited_for_a_purge_delivers_nothing`, `a_job_that_succeeds_while_the_purge_waits_leaves_no_row`, `a_job_retried_while_the_purge_waits_leaves_no_row`, `a_job_returned_to_pending_while_the_purge_waits_leaves_no_row` and `a_retry_that_supersedes_an_older_job_does_not_deadlock_with_a_purge`. The household half is open.
- [ ] 15.4 Make the household purge quiesce H's jobs: set `cancel_requested` on running household jobs, fail enqueue with `household-deleted` and skip promotion and claim once `core.households.deleted_at` is set, and repeat the purge pass until no scheduled, pending or running household job of H remains (D3, D5, D9). Prove with failing tests:
  - `household_deleted_requests_cancel_of_running_jobs`
  - `running_job_retry_after_household_deleted_ends_cancelled`
  - `enqueue_in_deleted_household_fails_household_deleted`
  - `claim_skips_jobs_of_deleted_household`
  - `purge_repeats_until_racing_follow_up_is_cancelled`
  - `instance_purge_job_for_deleted_household_still_runs`
- [ ] 15.3 Add `Events::lanes_passed` (R68) and make retention use the same predicate. Prove with failing tests:
  - `lanes_passed_true_when_all_matching_lanes_passed`
  - `lanes_passed_false_with_one_lagging_lane`
  - `lanes_passed_false_while_backfill_running`
  - `lanes_passed_foreign_household_is_not_found`

## 16. SSE stream basics

- [ ] 16.1 Add the hub task and `GET /api/v1/events` (`RouteMeta.streaming`) with household filtering, the `retry:` preamble and heartbeats (D8). Prove with failing tests:
  - `stream_returns_event_stream_with_retry_field`
  - `unauthenticated_stream_is_401_problem`
  - `link_principal_is_403`
  - `other_household_events_never_sent`
  - `idle_stream_sends_comment_every_25s` (paused tokio clock)
- [ ] 16.2 Add `StateChange` with RFC 8620 shape, coalescing, scope filtering and disabled-module filtering. Prove with failing tests:
  - `file_created_yields_state_event_keyed_by_household_within_1s`
  - `token_without_files_read_gets_no_files_state`
  - `disabled_module_collections_omitted`
  - `changes_within_250ms_coalesce_into_one_state_event`
- [ ] 16.3 Add the `events` object to `/.well-known/stube` (R41). Prove with failing test `discovery_advertises_events_with_retention`.

## 17. SSE re-validation and limits

- [ ] 17.1 Add re-validation every 60 s and on `membership.removed` and `dev.stube.core.token.revoked` (R36, R64). Prove with failing tests:
  - `removed_member_gets_reauth_within_5s`
  - `token_revoked_event_for_stream_sid_closes_within_5s`
  - `token_revoked_for_other_sid_keeps_stream`
  - `stream_sends_reauth_and_closes_at_token_exp`
- [ ] 17.2 Add connection limits and slow-consumer handling. Prove with failing tests `fifth_stream_is_429_with_retry_after` and `slow_consumer_gets_reset_and_close`.

## 18. SSE resume, reset and CloudEvents

- [ ] 18.1 Add `Last-Event-ID` replay against the database head with a gap-free switch to live. Prove with failing tests:
  - `reconnect_replays_missed_events_without_gap_or_duplicate`
  - `reconnect_to_lagging_process_gets_no_reset`
  - `state_id_is_highest_coalesced_position`
- [ ] 18.2 Add the `reset` cases with `id: <head>`. Prove with failing tests:
  - `pruned_last_event_id_gets_reset_with_head_id`
  - `unparseable_last_event_id_gets_reset_invalid_id`
  - `more_than_10000_behind_gets_reset`
  - `id_ahead_of_head_gets_reset`
- [ ] 18.4 Use household positions for every SSE `id`, the reset id and the 10,000-behind window, never the instance `core.event_position` (D8). Prove with failing tests:
  - `sse_ids_unaffected_by_other_household_commits`
  - `reset_id_is_household_head_not_instance_head`
  - `behind_window_counts_household_positions_only`
- [ ] 18.3 Add the `types` opt-in with per-event `Authz::check` and batch dedupe. Prove with failing tests:
  - `readable_rename_sent_as_cloudevent`
  - `unreadable_subject_dropped`
  - `revoked_share_stops_cloudevents`
  - `non_client_visible_type_never_sent`
  - `one_check_per_subject_per_batch`

## 19. Dart client

- [x] 19.1 Add `EventStream` to `clients/packages/stube_core`, over the existing wire contract (D8) and the account session's authenticated transport. It is bound to one `HouseholdScope` and one session, sends no request once either is stale, never follows a redirect, and reconnects with a bounded backoff. It resumes with `Last-Event-ID`, hands each `state` collection to the consumer (who runs `/changes` for it), hands `reset` to the consumer for a full resync (keeping the reset id) and reconnects with a fresh token on `reauth`. It has no module-specific logic and no CloudEvent opt-in. Prove with Dart tests, over a fake streamed HTTP client:
  - `state_event_triggers_changes_for_collection`
  - `reset_triggers_full_resync_and_keeps_reset_id`
  - `reconnect_sends_last_event_id`
  - `reauth_refreshes_token_before_reconnect`
  - `stale_session_sends_nothing_and_delivers_nothing`
  - `a_redirect_is_never_followed_and_the_token_goes_nowhere_else`
- [ ] 19.2 Regenerate `server/openapi.json` and the Dart client once `GET /api/v1/events` is served (16.1). It stays open until then; 19.1 does not wait for it.

## 20. Integration and verification

- [ ] 20.1 Add end-to-end test `upload_flow_enqueues_job_publishes_event_and_pushes_state_change`: a fake module enqueues in a transaction, the handler publishes, the subscriber runs, and an SSE client gets `state`. Document the `[jobs]` config, `stube worker` and the dedicated-Postgres recommendation in `README.md`.
- [ ] 20.2 Run `make check` and the project `verify` skill; both pass.

## 21. Snapshot backfill

- [x] 21.1 Add the backfill columns on `core.event_lanes` in a new forward-only migration `0004_event_backfill.sql`, plus the startup validation that every `backfill: true` subscriber has a `SnapshotSource` for each matched type (D12). Prove with failing tests `backfill_subscriber_without_snapshot_source_rejected` and `lane_loop_skips_lanes_in_backfill`.
- [x] 21.2 Add triggers: eager lane creation at registration, `module.enabled` and own-module `module.purged`, each starting a backfill fenced on the lane. Prove with failing tests `new_backfill_subscriber_creates_lanes_for_enabled_households`, `router_schedules_initial_backfill_for_subscriber_registered_at_head`, `module_reenabled_starts_backfill` and `own_module_purged_starts_backfill`.
- [x] 21.3 Add the `core.event-backfill` job: paging in a `HouseholdTx`, the stored cursor, and resuming live delivery from `backfill_from`. Prove with failing tests:
  - `snapshot_records_delivered_before_live_events`
  - `backfill_resumes_after_crash_at_stored_page`
  - `concurrent_backfill_deduplicated`
  - `rename_during_backfill_delivered_after_snapshot`
  - `module_disabled_mid_backfill_stops_job`
- [x] 21.3b Read a page again without using an attempt when a handler answers `not-settled` (D12). Prove with failing tests `a_page_that_waits_for_older_transactions_uses_no_attempt` and `a_waiting_page_lets_its_module_be_turned_off`.
- [ ] 21.4 Fence restarted backfills with a generation so stale jobs cannot deliver a page, advance a cursor or complete a newer run. Prove with failing tests `restart_fences_an_older_backfill_page_before_delivery_or_progress`, `restart_fences_an_older_backfill_completion`, `restart_resets_adopted_backfill_job_retry_state` and `restart_rolls_back_when_no_queued_job_accepts_new_generation`.

## 22. Household job list

- [x] 22.1 Show a household only the kinds that declare `JobKind::household_visible()` (D6, module contract 1.47), in the list and the single-job routes; the instance routes keep all. Prove with `stube` `tests/household_job_list.rs::saved_entries_are_not_in_the_household_job_list`, `the_household_job_list_shows_work_that_people_asked_for` and `stube-jobs` `registry::tests::a_kind_is_shown_only_when_it_says_so`.

## 23. Jobs follow their kind

- [x] 23.1 Move waiting jobs to the queue their kind runs on (D5). Prove with `a_waiting_job_follows_its_kind_to_another_queue` and `stube-search` `search_jobs_of_an_older_server_still_run`.

## Spec amendments

- "Household job administration" covered every job of the household. The new requirement "Household jobs are those that people asked for" narrows it to the kinds that a person starts as such; a job of another kind answers `not-found` (22.1).
- "Jobs follow their kind to a new queue" is new: a claim loop claims only the kinds of its queue, so changing the queue of a kind left the jobs of an older server waiting for ever (23.1).
