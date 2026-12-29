# Tasks

Each group is one PR of under ~500 changed lines. Each task starts by writing the named failing test. Commit scopes: `core` (`stube-sdk`), `mcp` (`stube-mcp`), `server` (wiring).

All dependencies are earlier changes (core-foundation, api-gateway, identity, authorization, jobs-and-events), so no group carries a `Requires:` line. Other changes cite groups 1, 5, 6, 9 and 10 (design D15); keep those numbers stable.

## 1. Contribution contract in stube-sdk

- [x] 1.1 Add `stube-sdk::mcp`: `ToolSpec`, `ToolAnnotations`, `Exposure`, `OutputTrust`, `ResourceSpec`, `PromptSpec` and `ParityExemption`, all `#[non_exhaustive]` with builders and registered as `Contributions` types; failing test `mcp::tests::tool_spec_builder_requires_all_annotations`.
- [x] 1.2 Add `Module::call_tool`, `read_resource` and `get_prompt` (`BoxFuture`) with default bodies that return `not-found`, and `ToolCallCtx`; failing test `module::tests::module_without_contributions_reports_not_found_for_any_tool`.
- [x] 1.3 Add the `ConsentExtension` trait (`applies_to`, `needs_consent(account, client, household)`, `sections`, `on_granted`) and its types; failing test `consent::tests::extension_applies_only_to_its_resource`.

## 2. Contribution validation and transport skeleton (disabled by default)

- [x] 2.1 Add the `Contributions` validation hook with these rules: action regex, name ≤ 64 characters, `core_` reserved, duplicates, read-only plus destructive, exposure requires destructive, 2020-12 meta-schema, external `$ref`, object root, reserved `idempotency_key`. It collects all errors. Failing tests `validate::rejects_duplicate_tool`, `rejects_contradictory_annotations`, `rejects_exposing_tool_without_destructive`, `rejects_external_ref`, `rejects_reserved_idempotency_key`, `collects_every_error_before_failing`.
- [ ] 2.2 Create crate `stube-mcp` with rmcp `~3.12` and a `StubeMcp: ServerHandler` (versions `[2026-07-28, 2025-11-25]`) mounted at `/mcp` when `mcp.enabled`. Failing tests `endpoint::server_discover_lists_both_versions_and_subscribe`, `endpoint::unknown_version_returns_32022_with_supported_list`, `endpoint::missing_protocol_header_returns_32020`, `endpoint::mcp_name_mismatch_returns_32020`, `endpoint::base64_mcp_name_is_decoded`, `endpoint::initialize_with_older_version_negotiates_2025_11_25`.
- [ ] 2.3 Add the Origin/Host guard (403 `forbidden`), and 405 `method-not-allowed` for GET or DELETE without a session. Ignore `Mcp-Session-Id` on modern requests. Add the top-level `mcp` member to `/.well-known/stube`. Failing tests `endpoint::foreign_origin_is_403_problem`, `absent_origin_passes`, `get_without_session_is_405_problem`, `modern_request_never_echoes_session_id`, and `discovery_document_lists_mcp_endpoint` (in `stube`).
- [x] 2.4 Add `server/crates/stube-sdk/wit/mcp.wit` from design D3, versioned like `MODULE_CONTRACT_VERSION`; failing test `wit::tests::mcp_wit_parses_with_contract_version`.

## 3. Resource-server authentication and rate limits

- [x] 3.1 Serve `/.well-known/oauth-protected-resource/mcp`, listing every grantable scope and neither `offline_access` nor `instance:admin`; failing test `auth::prm_lists_grantable_scopes_only`.
- [x] 3.2 Add the header-only bearer layer behind the gateway's per-IP limiter: `TokenVerifier`, `aud ∋ /mcp`, `kind = Agent` only, gateway household binding, and 401 challenges. Failing tests `auth::missing_token_is_401_with_challenge`, `expired_token_has_invalid_token_error`, `api_audience_token_is_rejected`, `pat_is_rejected`, `query_string_token_is_ignored`, `token_without_hh_is_rejected`, `removed_member_is_rejected`, `service_kind_token_is_rejected`, `link_kind_token_is_rejected`, `unauthenticated_body_is_never_read`, and `mcp_token_is_rejected_by_rest_api` (in `stube`).
- [x] 3.3 Add per-(household, client) and per-account `governor` limiters placed before the body is read; failing tests `limits::burst_of_31_tool_calls_throttles_the_31st`, `limits::other_client_unaffected`, `limits::account_cap_spans_clients`. A bucket that is full again is dropped once a minute; test `limits::clients_that_owe_nothing_are_forgotten_after_a_minute`.
- [x] 3.4 Add the 413 body limit and `RpcPeek`, and the scope gate with `write ⊇ read` and `extra_scopes`, returning 403 `insufficient_scope`. Failing tests `auth::oversized_chunked_body_is_413_problem`, `auth::read_token_cannot_call_write_tool`, `auth::admin_tool_challenge_lists_core_admin`.

## 4. Approvals and consent

- [x] 4.1 Add migration `0001_mcp_approvals` (RLS through helpers, partial unique index); failing test `migrations::approvals_rls_hides_other_households`.
- [x] 4.2 Add the request-time approval lookup (30 s cache) and the tool-snapshot filter; failing tests `auth::revoked_approval_is_rejected_within_30_seconds` (paused clock) and `auth::tool_added_after_approval_is_hidden_and_unknown`.
- [x] 4.3 Implement `ConsentExtension` for `/mcp`: `needs_consent` when no active approval exists or the snapshot changed; sections with tools by scope and destructive flag; the unattended choice hidden for guests; `on_granted` inserting the approval and emitting `dev.stube.core.mcp-approval.created`. Failing tests `consent::needs_consent_without_active_approval`, `consent::needs_consent_after_catalog_change`, `consent::tools_say_per_area_what_they_may_do`, `consent::every_role_is_told_that_nothing_asks_first`. Amended: the sections are one per module, each tool is named by its title and says whether it can see, see and change, or see, change and delete, from its annotations; no unattended choice until group 9 asks for confirmation, instead a sentence that changes and deletions happen without asking (`consent::every_role_is_told_that_nothing_asks_first` replaces the guest test); also `consent::write_lists_the_read_tools_of_its_own_area_only` and `consent::an_approval_from_before_write_implied_read_is_asked_again` (write implies read, as at call time), `consent::access_follows_the_annotations` and `consent::the_core_catalog_only_sees`.

## 5. Tool pipeline

- [x] 5.1 Create the dev-only crate `stube-testkit` with the `demo` module (get, create, rename, delete and resource type `item`, all through shared service functions); failing test `demo::tests::rest_and_service_agree_on_create`.
- [x] 5.2 Aggregate contributions into an immutable catalog sorted by name (`ttlMs` 300000, `cacheScope` `private`), filtered by scopes, per-household enablement (30 s cache) and approval snapshot. Failing tests `catalog::tools_list_is_sorted_and_stable`, `catalog::tools_list_is_filtered_by_scope`, `catalog::write_scope_implies_read`, `catalog::disabled_module_is_hidden_and_unknown`, `catalog::other_household_unaffected`.
- [x] 5.3 Validate arguments before dispatch, returning a 400 `validation` problem with JSON pointers. Produce structured output plus a mirrored text block, and enforce `outputSchema`. Failing tests `pipeline::invalid_arguments_do_not_dispatch`, `pipeline::result_is_structured_and_mirrored`, `pipeline::non_conforming_output_is_internal_error`.
- [x] 5.4 Map problems to `isError` results with `_meta["dev.stube/problem"]`, panics to `-32603`, and unknown tools to `-32602`. Mark `UserControlled` output untrusted. Failing tests `pipeline::precondition_failed_maps_to_tool_error`, `pipeline::panic_hides_detail`, `pipeline::unknown_tool_is_32602`, `pipeline::hidden_object_is_not_found`, `pipeline::visible_readonly_object_is_forbidden`, `pipeline::user_controlled_output_carries_provenance`.
- [x] 5.5 Publish output schemas open and keep input schemas closed, and compare every answer the server tests read with a closed form of its schema (#2612). Failing tests `tool_schemas::clients_get_open_answers_and_closed_arguments`, `published::an_added_field_is_accepted_at_every_depth`.

## 6. Core tools and parity harness

- [x] 6.1 Build the parity runner in `server/crates/stube/tests/parity/` (`ParityCase` with projection, REST and MCP drivers, throwaway database) and the coverage test (case or exemption per tool, `extra_scopes` equal to the route's). Failing tests `parity::demo_get_matches_rest`, `parity::demo_denied_matches_rest`, `parity::every_tool_has_case_or_exemption`, `parity::extra_scopes_match_routes`.
- [x] 6.2 Add `core_whoami` (equal to `GET /api/v1/me/session`) and `core_list_households` (equal to `GET /api/v1/me/households`); failing tests `parity::whoami_matches_rest`, `parity::households_match_rest`, `core_tools::lists_memberships_and_marks_current`, `core_tools::left_household_is_absent`, `core_tools::whoami_without_core_read_is_403`.
- [x] 6.3 Add `core_resolve` (≤ 100 IDs, limited to scope and enablement, untrusted output) using the `/api/v1/objects/resolve` service; failing tests `core_tools::resolve_returns_visible_objects_only`, `core_tools::resolve_rejects_101_ids`, `parity::resolve_matches_rest`.

## 7. Approvals REST

- [ ] 7.1 Add `GET /api/v1/mcp/approvals` and `DELETE /api/v1/mcp/approvals/{id}` as `RouteSpec`s (`Replay` idempotency; own, or `view_audit`/`manage`; `Agent` rejected), emitting `dev.stube.core.mcp-approval.deleted`. Failing tests `approvals_api::member_revokes_own`, `member_cannot_revoke_others_404`, `admin_revokes_member_approval_by_id`, `repeated_delete_with_same_key_returns_stored_204`, `agent_principal_is_403`, `revoke_forces_consent_again`.
- [ ] 7.2 Regenerate `server/openapi.json` and the Dart client, and update affected apps (none yet); proven by the OpenAPI snapshot test failing until regenerated, then `make dart-check` passing.

## 8. Audit log

- [x] 8.1 `core.mcp_audit`, its RLS, the instance-scope DELETE policy and its indexes already shipped in `0001_mcp_approvals` (group 4). Proven by `migrations::audit_rls_hides_other_households` (household isolation) and `migrations::instance_scope_deletes_audit_across_households` (instance-scope DELETE).
- [x] 8.2 Write one row per dispatched `tools/call` in its own `HouseholdTx`, with HMAC over the JCS arguments. Add the per-minute aggregator for throttled and scope-denied calls. Failing tests `audit::successful_call_is_recorded`, `audit::denied_call_records_not_found_problem`, `audit::key_order_does_not_change_hash`, `audit::rolled_back_call_is_still_recorded`, `audit::arguments_are_not_stored`, `audit::throttled_calls_aggregate_into_one_row`.
- [ ] 8.3 Add `GET /api/v1/mcp/audit` (sealed cursor, newest first, own or `view_audit`, `Agent` rejected), hourly retention pruning in `InstanceTx`, and a `household.deleted` purge subscriber for approvals and audit. Failing tests `audit_api::admin_sees_all_members`, `member_sees_own_only`, `agent_principal_is_403`, `entries_older_than_retention_are_pruned`, `household_deleted_purges_mcp_rows`.
- [ ] 8.4 Regenerate `server/openapi.json` and the Dart client for the audit endpoint; proven by the OpenAPI snapshot test, then `make dart-check`.

## 9. Confirmation of destructive tools

- [x] 9.1 `core.mcp_confirmations` already exists in `0001_mcp_approvals` (group 4). Implement the confirmation decision, the fixed-template message, and `InputRequired` with a `requestState` sealed by `Sealer::derive("mcp/confirmation-state/v1", household)` whose nonce is consumed just before the tool runs and given back when it refuses the call (D5). Include the unattended-write bypass and the `mcp:confirmation-required` fallback, so no destructive tool runs without one of the three. Failing tests `confirm::destructive_call_asks_first`, `confirm::accepted_retry_runs_tool`, `confirm::decline_is_409_mcp_problem_and_audited`, `confirm::state_for_another_call_reasks`, `confirm::expired_state_reasks`, `confirm::state_used_twice_reasks`, `confirm::refused_run_gives_the_confirmation_back`, `confirm::broken_run_keeps_the_confirmation_used`, `confirm::message_contains_no_user_text`, `confirm::message_names_single_objects_and_counts_lists`, `confirm::unattended_approval_skips_question`, `confirm::unattended_approval_does_not_skip_exposing_tool` (demo tool with `Exposure::ExposesOutsideHousehold`), `confirm::client_without_elicitation_gets_confirmation_required`, `mcp_oauth::a_restore_asks_first_and_runs_once_confirmed`.
- [x] 9.2 Replace the interim consent sentence with the unattended-writes choice, hidden for guests and where it would change nothing, and the statement that exposing tools always ask; stored `false` approvals start asking, and a changed choice applies to the next call. Failing tests `consent::choice_is_offered_when_a_tool_can_delete_and_never_to_guests`, `consent::changes_that_never_ask_are_said_so`, `confirm::revoked_approval_runs_nothing_destructive`, `confirm::tool_missing_from_the_stored_approval_does_not_run`, `confirm::unattended_approval_does_not_outlive_the_role`, `consent::unattended_choice_ends_with_the_membership`, `mcp_oauth::a_restore_asks_first_and_runs_once_confirmed` (approves again with the choice ticked, then is demoted and promoted).
- [x] 9.3 Add legacy inline `elicitation/create` and the expired-nonce sweep (migration `0002_mcp_confirmation_sweep`). Check the whole admission again after the answer, and bind sessions to (account, client, household) from the `initialize` response, so nobody else can answer. Failing tests `confirm::legacy_session_elicits_inline`, `confirm::yes_does_not_outlive_what_the_call_came_in_with`, `confirm::another_client_cannot_answer_in_the_session`, `confirm::expired_nonces_are_swept`.
- [x] 9.4 A scripted client restores a file's previous save over HTTP on both protocol versions: accepted, declined, unanswered and unable to ask; everything but "accepted" leaves the content and the saves as they were. A tool whose hints contradict each other counts as destructive. Tests `mcp_confirm::only_a_yes_restores_the_previous_save`, `mcp_confirm::an_unanswered_question_changes_nothing`, `mcp_confirm::an_unanswered_question_in_an_older_session_ends_as_a_no` (ignored by default: it waits five minutes), `mcp_confirm::a_yes_after_signing_out_changes_nothing`, `mcp_confirm::a_yes_without_access_is_refused`, `mcp_confirm::a_retry_during_the_question_runs_the_call_once`, `confirm::contradicting_hints_ask`.
- [ ] 9.5 Split `calendar_put_event` into creating and replacing an event, so that adding an event no longer asks: today the one tool is destructive because it can replace. Not needed for safety.
- [x] 9.6 Show the name of each object named outside a list in the question, after its type and in harmless form, with a note when somebody else added or last changed it (`ObjectSummary::by_others`, set by the Files and album resolvers). Failing tests `confirm::message_shows_the_name_last_and_harmless`, `confirm::message_falls_back_to_the_id`, `resolvers::somebody_elses_file_is_marked`, `photos_albums::the_question_before_a_removal_names_the_album`, and the question text in `mcp_confirm`.
- [x] 9.7 Let at most 5 calls of one client wait for an answer in legacy sessions; refuse the next with `rate-limited` and say why. Failing test `confirm::a_client_waits_for_five_answers_at_most`.

## 10. Idempotency over MCP

- [ ] 10.1 Inject `idempotency_key` into the schemas of tools that are not read-only (required on destructive ones), strip it before dispatch, and give `_meta` precedence; failing tests `idem::schema_has_key_for_mutating_tools_only`, `idem::destructive_call_without_key_is_validation_error`.
- [ ] 10.2 Route the key through the gateway's `Idempotency` trait (fingerprint tool + args HMAC; `InputRequired` never stored; a result whose problem is marked not replayable is not stored and releases the key, which needs a way to read the mark that `Problem` does not offer yet, D6); failing tests `idem::not_replayable_result_is_not_stored`, `idem::retry_with_same_key_returns_stored_result`, `idem::same_key_other_args_is_422`, `idem::concurrent_same_key_is_409`, `idem::confirmed_retry_executes_once`, `parity::demo_create_idempotency_matches_rest`.
- [ ] 10.3 Store results sealed when the tool's REST counterpart is `ReplaySealed` (`IdemKey.sealed = true`, `Sealer::derive("stube/idempotency/v1", household ‖ principal ‖ client ‖ key value)`), and make the parity coverage test fail on an unsealed store for a sealed route. Failing tests `idem::sealed_route_row_holds_no_plaintext_secret` (testkit `demo_issue_secret`), `idem::sealed_replay_returns_secret_to_same_client`, `idem::denied_sealed_call_stores_nothing`, `parity::demo_issue_secret_replay_matches_rest`, `parity::sealed_route_with_unsealed_mcp_store_fails`.

## 11. Resources and prompts

Read-only dispatch can precede mutation replay (10). It uses the SDK's `ResourceSpec` and `Module::read_resource` (1), validation and header checks (2), approved requests (3–4), and the catalog (5). Listing, subscriptions, prompts and resolver summaries are independent.

- [x] 11.1 Implement `resources/read` for registered module content with an approved read tool, household enablement and `Authz` `view`. Failing test `registered_resource_requires_current_read_access`.
- [ ] 11.4 Extend `resources/read` to core resources and resolver summaries, mapping errors to `-32602` (`-32002` for legacy). Failing tests `resources::readable_household`, `resources::summary_for_types_without_spec`, `resources::other_member_account_is_not_found`, `resources::foreign_scheme_is_not_found`, `resources::cross_household_is_not_found`.
- [ ] 11.2 Implement `resources/templates/list` and `resources/list` (listable types, `Authz::list_objects`, sealed cursor, resolver titles marked untrusted); failing test `resources::list_shows_only_shared_items`.
- [ ] 11.3 Implement `prompts/list` and `prompts/get`, with argument validation and untrusted marking; failing test `prompts::missing_required_argument_is_32602`.

## 12. Progress and cancellation

- [ ] 12.1 Implement `ToolCallCtx::progress` (sent only with a token, strictly increasing); failing tests `progress::reaches_caller_on_sse`, `progress::no_token_means_json_response`.
- [ ] 12.2 Implement cancellation on stream close and on legacy `notifications/cancelled` (roll back, audit `cancelled`); failing tests `cancel::closing_stream_rolls_back_demo_create`, `cancel::legacy_cancel_notification_stops_call`.

## 13. Subscriptions and stream re-validation

- [ ] 13.1 Implement `accepted_subscription_filter` and `listen`: each URI passes the catalog gate and `Authz` `view`, events fan out from `Events`, and `view` is re-checked per event. Failing tests `subs::update_is_pushed_with_subscription_id`, `subs::out_of_scope_uri_is_dropped_from_ack`, `subs::access_lost_stops_updates`.
- [ ] 13.2 Add the stream registry: close at `exp`, re-validate every 60 s, and re-validate at once on `dev.stube.core.membership.removed`, `dev.stube.core.token.revoked` and `…mcp-approval.deleted` events. Failing tests `streams::listen_closes_at_token_exp`, `streams::approval_revocation_closes_listen_within_a_second`, `streams::removed_member_stream_closes`, `streams::token_revoked_event_closes_matching_sid`.
- [ ] 13.3 Make stream re-validation read `core.mcp_approvals` instead of the moka cache, and evict the (household, account, client) cache entry in the `mcp-approval.deleted` handler before re-validating. Failing tests `streams::approval_revocation_closes_listen_within_a_second` (listen stream opened inside the 30 s cache window before the revoke), `streams::ticker_ignores_pre_revocation_cache_entry`, `auth::revoked_approval_401_before_cache_ttl`.

## 14. Legacy sessions

- [ ] 14.1 Add the 60-min idle sweeper and DELETE handling to the sessions bound in 9.3. Failing tests `legacy::deleted_session_is_404`, `legacy::idle_session_expires_after_60_minutes`, `legacy::restart_ends_sessions_and_reinitialize_works`.
- [ ] 14.2 Support resumability with `Last-Event-ID` (5 min / 1000 events) and legacy `resources/subscribe` on the GET stream. Failing tests `legacy::reconnect_replays_missed_events`, `legacy::stale_event_id_replays_nothing`, `subs::legacy_subscribe_pushes_on_get_stream`.

## 15. Enablement and verification

- [ ] 15.1 Add the `stube admin mcp approve --household <id> --account <id> --client <id> --scope … [--unattended-writes]` operator command, so that tokens minted with `stube admin token --kind agent` have an approval; failing test `cli::admin_mcp_approve_creates_active_approval`.
- [ ] 15.2 Default `[mcp] enabled` to `true` and document `stube-mcp` and `stube-testkit` in `CLAUDE.md`'s layout; failing test `config::mcp_enabled_by_default`.
- [ ] 15.3 Extend `.claude/skills/verify/SKILL.md`. Mint a token with `stube admin token --household <id> --account <id> --scope core:read --kind agent` and approve it with `stube admin mcp approve`. Then check: the PRM document; a 401 challenge for unauthenticated `/mcp`; a 403 for a foreign `Origin`; a legacy `initialize` (2025-11-25) returning `Mcp-Session-Id`, followed by `tools/list` containing `core_whoami`; and a modern `server/discover` plus `tools/list` (2026-07-28 headers and `_meta`) containing `core_whoami`. Proven by running the skill and seeing `verify: ok`.
- [ ] 15.4 Run `make check` and the project `verify` skill; both pass.
