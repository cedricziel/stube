# Tasks

Proposed, **not approved**: nothing here starts before the PR for this change is approved. Every task is host-only Dart (`dart test` in `clients/packages/stube_core`, `flutter test` in `clients/apps/photos`) against fakes (`MockClient`, an in-memory `ServerStorage`, a fake clock and a fake lifecycle); no device or simulator. Each task names the failing tests that prove it; run them before the production code and record the red output in the PR. One group per PR, each under about 500 changed lines; split at the task boundary if one runs over.

## 1. stube_core: read-only discovery fetch (scope `sdk`)

Requires: mobile-apps group 5 ("stube_core: server registry and discovery (scope `sdk`)")

- [ ] 1.1 Add `ServerRegistry.fetchDiscovery(Server)` returning the capability members or a typed failure, reusing the 15 s and 256 KiB bounds, with no write and no OpenID request. Failing tests in `server_registry_fetch_test.dart`: `fetch_returns_capability_members_and_omits_reserved_ones`, `fetch_writes_nothing_and_leaves_servers_and_storage_identical`, `fetch_never_requests_openid_configuration`, `fetch_sends_no_authorization_header_and_no_cookie`, `fetch_of_a_document_without_capability_members_is_empty_not_failed`.
- [ ] 1.2 Treat a changed server identity as a failure. Failing tests: `changed_public_url_is_server_identity_changed_and_storage_is_untouched`, `changed_openid_link_is_server_identity_changed`, `missing_public_url_or_link_that_the_stored_document_had_is_server_identity_changed`, `redirect_to_another_origin_is_server_identity_changed`, `equivalent_public_url_spellings_are_not_a_change`, `an_older_server_without_public_url_stays_accepted`.
- [ ] 1.3 Classify other failures and parse `Retry-After`. Failing tests: `timeout_and_connection_error_are_unreachable`, `non_json_oversize_and_non_stube_body_are_not_a_stube_document`, `status_429_and_503_set_retry_at_from_seconds_and_from_http_date`, `retry_after_is_capped_at_ten_minutes_and_garbage_sets_no_deadline`.

## 2. stube_core: DiscoveryAvailability (scope `sdk`)

Requires: mobile-search-availability-refresh group 1

- [ ] 2.1 Add `DiscoveryIdentity`, `DiscoverySnapshot` and the four-state `CapabilityAvailability` with `lastKnown`, `offered` and `confirmed`, and `bind` and `refresh` for the six triggers; export them from `stube_core.dart`. Failing tests in `discovery_availability_test.dart`: `every_trigger_fetches_once_and_reaches_a_terminal_status` (all six, none left pending), `member_present_is_supported_and_absent_is_unsupported_only_after_success`, `pending_is_unknown_and_confirmed_is_false`, `a_failure_keeps_last_known_and_is_never_supported`, `a_failure_never_newly_offers_the_capability`, `last_known_is_per_origin_and_never_crosses_servers`, `confirmed_switch_fetch_does_not_confirm_the_new_identity`, `rebinding_an_equal_identity_starts_no_cycle`.
- [ ] 2.2 Bind results to identity and cycle. Failing tests: `reply_after_account_change_is_discarded_and_does_not_confirm_the_new_account`, `reply_after_session_replacement_is_discarded`, `reply_after_confirmed_switch_is_discarded`, `unbinding_discards_the_in_flight_reply_and_resets_to_idle`, `a_discarded_result_is_flagged_and_changes_no_snapshot`, `status_and_confirmation_are_not_readable_under_another_identity`.
- [ ] 2.3 Coalesce, debounce and honour `Retry-After`. Failing tests: `launch_foreground_and_retry_join_one_request`, `a_new_cycle_sends_its_own_request_and_abandons_the_old_one`, `foreground_inside_the_window_reuses_the_result_and_sends_nothing`, `foreground_after_a_failure_inside_the_window_sends_nothing`, `manual_retry_and_identity_triggers_ignore_the_debounce`, `retry_after_blocks_every_trigger_until_the_deadline_and_ends_failed_at_once`, `a_pending_status_always_has_a_request_in_flight`.

## 3. Photos app: bind the active identity (scope `app-photos`)

Requires: mobile-search-availability-refresh group 2; mobile-apps groups 7–9

Task-level prerequisites the checker cannot express: the shipped restore (35.3), account selection (35.5), sign-in (35.10) and sign-out (35.18) paths in `app_root.dart` that this wires into; group 35 as a whole is not claimed. #815 group 6 reads the snapshot and is not wired here.

- [ ] 3.1 Build one `DiscoveryAvailability` in `_Services`, bind it after restore and on every account selection, sign-in, sign-out and confirmed switch, bump `sessionGeneration` on reauthentication, and run `launch` and `foreground` through the app lifecycle. Failing tests in `clients/apps/photos/test/app_root_discovery_refresh_test.dart`: `launch_binds_the_restored_account_and_fetches_once`, `a_foreground_return_refreshes_once_and_a_second_inside_the_window_sends_nothing`, `selecting_another_account_binds_it_and_discards_the_old_reply`, `confirmed_switch_binds_the_new_server_and_fetches_again`, `reauthentication_starts_a_new_cycle`, `sign_out_unbinds_and_sends_nothing`, `no_listener_or_timer_survives_dispose`.
- [ ] 3.2 Route `serverIdentityChanged` to the existing switch prompt only on a person's action, and expose the snapshot to consumers without a new screen. Failing tests: `server_identity_changed_offers_the_existing_switch_prompt_only_on_a_tap`, `a_refresh_never_changes_the_saved_server_until_switch_is_confirmed`, `a_failed_refresh_shows_no_new_screen_and_changes_no_existing_one`.

## 4. Skills and final verification (scope `ui`)

Requires: mobile-search-availability-refresh group 3

- [ ] 4.1 Update the `stube-ui` row for `clients/packages/stube_core` ("Auth, sync, server discovery") to name `DiscoveryAvailability` and its read-only rule. No behavior changes, so no new failing test; the check is review plus `make spec-check`.
- [ ] 4.2 Run `make check` and the project `verify` skill after the implementation groups land. No user guide or screenshot changes: availability is an internal flag and the switch prompt already ships.
