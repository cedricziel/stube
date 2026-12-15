# Tasks

Proposed, **not approved**: nothing here starts before the PR for this change is approved. Every task is host-only Dart (`dart test` in `clients/packages/stube_core`, `flutter test` in `clients/apps/photos`) against fakes (`MockClient`, an in-memory `ServerStorage`, a fake clock and a fake lifecycle); no device or simulator. Every test in groups 1–3 runs against the real `ServerRegistry` over a `MockClient` (`package:http/testing`) with in-memory storage, never a fake registry; a `MockClient` asserts the request a refresh sends, never the platform's redirect behavior, and clocks are injected. Group 3's mapping to #815's gate test names is in the table at the end. Each task names the failing tests that prove it; run them before the production code and record the red output in the PR. One group per PR, each under about 500 changed lines; split at the task boundary if one runs over.

## 1. stube_core: read-only discovery fetch (scope `sdk`)

Requires: mobile-apps group 5 ("stube_core: server registry and discovery (scope `sdk`)")

- [ ] 1.1 Add `ServerRegistry.fetchDiscovery(Server)`, a separate path that never calls `add`, `confirmSwitch` or `_accept`, returning the capability members or a typed failure, with the 15 s and 256 KiB bounds, no write and no OpenID request. Failing tests in `server_registry_fetch_test.dart`: `fetch_returns_capability_members_and_omits_reserved_ones`, `fetch_writes_nothing_and_leaves_servers_and_storage_identical`, `fresh_metadata_does_not_short_circuit_the_fetch`, `fetch_never_requests_openid_configuration`, `fetch_sends_no_authorization_header_and_no_cookie`, `fetch_of_a_document_without_capability_members_is_empty_not_failed`.
- [ ] 1.2 Do not follow redirects. Failing tests (`MockClient` from `package:http/testing`): `request_is_a_get_with_follow_redirects_false`, `any_3xx_fails_closed_and_makes_no_second_request`, `same_origin_or_unparsable_location_is_redirected`, `cross_origin_location_is_server_identity_changed`.
- [ ] 1.3 Fail closed on a changed server identity, with the one comparison rule (lowercased scheme and host, explicit default port equal to none, origin-only `public_url`, exact path, query and fragment for the link). Failing tests: `changed_public_url_is_server_identity_changed_and_storage_is_untouched`, `only_the_openid_link_changed_is_server_identity_changed_and_not_written` (`add()` would overwrite it), `missing_or_cross_origin_openid_link_is_server_identity_changed`, `missing_public_url_that_the_stored_document_had_is_server_identity_changed`, `host_and_scheme_case_are_equal`, `explicit_default_port_equals_none` (Dart's `Uri` drops it, as `_normalized` already relies on), `trailing_slash_on_public_url_is_equal`, `link_path_and_trailing_slash_are_compared_exactly`, `an_older_server_without_public_url_stays_accepted`.
- [ ] 1.4 Classify other failures and parse `Retry-After`. Failing tests: `timeout_connection_error_and_5xx_are_unreachable`, `status_408_is_unreachable`, `404_and_410_are_not_a_stube_document`, `status_401_and_403_are_unexpected_status_and_are_never_resent_with_credentials`, `status_400_405_406_413_415_422_and_other_4xx_are_unexpected_status`, `no_status_class_newly_offers_the_capability`, `non_json_and_oversize_are_not_a_stube_document`, `status_429_and_503_set_retry_at_from_seconds_and_from_http_date`, `retry_after_is_capped_at_ten_minutes_and_garbage_sets_no_deadline`.

## 2. stube_core: DiscoveryAvailability (scope `sdk`)

Requires: mobile-search-availability-refresh group 1

- [ ] 2.1 Add `DiscoveryIdentity` (origin, account key), `DiscoverySnapshot` and the four-state `CapabilityAvailability` with `lastKnown`, `offered` and `confirmed`, `bind` and `refresh` for the six triggers and `unbind` and `forgetAccount`; export them from `stube_core.dart`. Failing tests in `discovery_availability_test.dart`: `every_trigger_fetches_once_and_reaches_a_terminal_status` (all six, none left pending), `member_present_is_supported_and_absent_is_unsupported_only_after_success`, `pending_is_unknown_and_confirmed_is_false`, `a_failure_keeps_last_known_and_is_never_supported`, `a_failure_never_newly_offers_the_capability`, `confirmed_switch_fetch_does_not_confirm_the_new_identity`, `a_bind_of_an_equal_identity_for_session_replacement_starts_a_new_generation`, `launch_with_no_bound_identity_sends_nothing`.
- [ ] 2.2 Bind results to identity and a coordinator-issued generation. Failing tests: `reply_after_account_change_is_discarded_and_does_not_confirm_the_new_account`, `reply_after_session_replacement_is_discarded`, `reply_after_confirmed_switch_is_discarded`, `a_discarded_reply_writes_neither_state_nor_last_known`, `unbinding_discards_the_in_flight_reply_and_resets_to_idle`, `a_discarded_result_is_flagged_and_changes_no_snapshot`, `last_known_is_keyed_by_origin_and_account_and_never_read_across_either`, `forgetting_an_account_drops_its_last_known`, `the_generation_is_issued_and_incremented_only_by_the_coordinator`, `the_stored_baseline_is_read_when_the_reply_arrives_and_a_registry_add_is_never_a_confirmation`.
- [ ] 2.3 Coalesce, run foreground as a fresh round and honour `Retry-After`. Failing tests: `manual_retry_joins_an_in_flight_round`, `a_new_generation_sends_its_own_request_and_abandons_the_old_one`, `foreground_unconfirms_and_supported_returns_only_from_its_own_round`, `foreground_within_two_seconds_of_a_slow_request_joins_it_and_sends_one_request` and `foreground_after_two_seconds_of_a_slow_request_supersedes_it_and_the_late_reply_changes_nothing` (fake clock, a `MockClient` response held by a `Completer`; the late reply writes no state and no `lastKnown`), `foreground_after_two_seconds_sends_a_new_request_and_never_reuses_an_old_result`, `identity_triggers_and_manual_retry_are_never_coalesced`, `retry_after_is_kept_per_origin_across_account_session_and_generation_changes`, `retry_after_does_not_apply_to_another_origin`, `a_discarded_429_still_sets_the_origins_retry_after`, `retry_after_blocks_every_trigger_and_ends_failed_at_once`, `no_round_retries_on_its_own` (no timer is scheduled, `unexpectedStatus` included), `a_pending_status_always_has_a_request_in_flight`.

- [ ] 2.4 Unbind on sign-out and a confirmed switch. Failing tests: `sign_out_unbinds_and_nothing_is_offered_or_sent`, `confirmed_switch_unbinds_until_the_new_account_is_bound`, `no_previous_account_or_origin_value_is_readable_while_unbound`, `an_in_flight_reply_arriving_while_unbound_is_discarded`, `a_bind_after_sign_in_starts_a_new_generation_and_a_round`.

## 3. Photos app: bind the active identity (scope `app-photos`)

Requires: mobile-search-availability-refresh group 2; mobile-apps groups 7–9

Task-level prerequisites the checker cannot express: the shipped restore (35.3), account selection (35.5), sign-in (35.10) and sign-out (35.18) paths in `app_root.dart` that this wires into; group 35 as a whole is not claimed. #815 group 6 reads the snapshot and is not wired here.

- [ ] 3.1 Build one `DiscoveryAvailability` in `_Services`, bind it after restore (`launch`) and on every account selection, sign-in, confirmed switch and session replacement or reauthentication, unbind and `forgetAccount` on sign-out, and call `foreground` from the app lifecycle. Failing tests in `clients/apps/photos/test/app_root_discovery_refresh_test.dart`: `launch_binds_the_restored_account_and_fetches_once`, `a_foreground_return_starts_a_fresh_round_and_a_second_within_two_seconds_joins_it`, `selecting_another_account_binds_it_and_discards_the_old_reply`, `confirmed_switch_binds_the_new_server_and_fetches_again` (the bind after sign-in on the new origin), `reauthentication_starts_a_new_generation`, `sign_out_unbinds_and_sends_nothing`, `confirmed_switch_unbinds_and_the_sign_in_on_the_new_server_binds_and_fetches`, `a_retry_of_a_refused_launch_that_calls_registry_add_rewrites_nothing_the_refresh_relies_on_and_confirms_nothing`, `no_listener_or_timer_survives_dispose`.
- [ ] 3.2 Expose the snapshot to consumers without a new screen, prompt or write. Failing tests: `server_identity_changed_opens_no_prompt_saves_nothing_and_offers_nothing`, `a_refresh_never_changes_the_saved_server`, `a_failed_refresh_shows_no_new_screen_and_changes_no_existing_one`. A re-confirm prompt or metadata refresh after `serverIdentityChanged` is a separate, unapproved follow-up and is not in this group.

## 4. Skills and final verification (scope `ui`)

Requires: mobile-search-availability-refresh group 3

- [ ] 4.1 Update the `stube-ui` row for `clients/packages/stube_core` ("Auth, sync, server discovery") to name `DiscoveryAvailability` and its read-only rule. No behavior changes, so no new failing test; the check is review plus `make spec-check`.
- [ ] 4.2 Run `make check` and the project `verify` skill after the implementation groups land. No user guide or screenshot changes: availability is an internal flag and a refresh opens no prompt.

## #815 gate test names (photos-online-search, read at origin head 3611c04b; not edited here)

Each runs against the real `ServerRegistry` over a `MockClient` with in-memory storage.

| #815 gate test | Group | Task |
| --- | --- | --- |
| `fetch_writes_nothing_and_leaves_servers_and_storage_identical`, `fetch_never_requests_openid_configuration` | 1 registry fetch | 1.1 |
| `changed_public_url_is_server_identity_changed_and_storage_is_untouched`, `only_the_openid_link_changed_is_server_identity_changed_and_not_written` | 1 registry fetch | 1.3 |
| `every_trigger_fetches_once_and_reaches_a_terminal_status`, `confirmed_switch_fetch_does_not_confirm_the_new_identity` | 2 coordinator | 2.1 |
| `reply_after_account_change_is_discarded_and_does_not_confirm_the_new_account`, `last_known_is_keyed_by_origin_and_account_and_never_read_across_either` | 2 coordinator | 2.2 |
| `foreground_unconfirms_and_supported_returns_only_from_its_own_round`, `manual_retry_joins_an_in_flight_round`, `a_pending_status_always_has_a_request_in_flight` | 2 coordinator | 2.3 |
| `selecting_another_account_binds_it_and_discards_the_old_reply`, `confirmed_switch_binds_the_new_server_and_fetches_again`, `reauthentication_starts_a_new_generation`, `sign_out_unbinds_and_sends_nothing` | 3 Photos wiring | 3.1 |
| `server_identity_changed_opens_no_prompt_saves_nothing_and_offers_nothing` | 3 Photos wiring | 3.2 |
