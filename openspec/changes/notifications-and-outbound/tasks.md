# Tasks

Each numbered group is one PR of under ~500 changed lines. Write the named test first and watch it fail. Database tests use the `stube-db` testcontainers support; egress tests use local listeners and a test resolver, never the internet; mail tests use an in-process SMTP sink. This change follows the eight core changes (and lands before any module that declares `notify`, `mail` or `http_outbound`), so `Requires:` lines cite core groups by number and exact title. Groups 1 to 3 touch only `stube-sdk`; groups 4 to 8 are `http_outbound`, 9 to 14 `mail`, 15 to 25 `notify` and Web Push. Migrations are forward-only and schema-only; there are no down migrations.

## Slice 1: the album notice, end to end

One pull request each, stacked, under about 500 changed lines, in the order of the groups below. Design D13 holds.

1. Group 3: the contract.
2. Groups 15 and 16: crate, tables and `send`.
3. Group 17: list over REST and MCP, with the access check.
4. Groups 18 and 22: read, dismiss and lifecycle.
5. Group 19: switching off.
6. Group 32: the web list.
7. Change `photos-album-notices`, which turns the bell on.
8. Change `photos-album-notices` group 2: "An album was shared with you".
9. Group 33: the Files folder notice.

Each REST pull request regenerates the OpenAPI document and Dart client. The group that changes the SDK updates the `stube-module` skill, and each pull request runs the `verify` skill. Group 34 is the open next slice. The groups after it are later work and keep their numbers.

## 3. `notify` contract, reserved ids and core capabilities

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)"); core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)")

- [x] 3.1 Add `NotificationKind`, `Channels` (`in_app`), `NewNotification`, `SendOutcome`, `NotifyError` and `From<NotifyError> for Problem`; prove with failing tests `notify::tests::title_over_120_chars_is_invalid` and `notify::tests::notify_error_maps_to_problem_type_and_status`
- [x] 3.2 Add the `Notify` trait, `ModuleCtx::notify()` bound to the calling module and gated by `notify`, and the `stube:core/notify` WIT interface; prove with failing tests `ctx::tests::notify_without_capability_is_capability_error` and `ctx::tests::notify_handle_is_bound_to_module_id`
- [x] 3.3 Add the `NotificationKind` validator (module prefix, category agreement on title and defaults); prove with failing tests `contributions::tests::notification_kind_with_foreign_prefix_fails_startup` and `contributions::tests::category_with_disagreeing_defaults_fails_startup`
- [x] 3.4 Reserve the module id `notify`; prove with failing test `registry::tests::reserved_notify_namespace_is_rejected_as_module_id` (amended: the host marks the capability as provided only with the service, task 16.4; no core kind needs `CoreModule` to declare it yet)
- [x] 3.5 Move `MODULE_CONTRACT_VERSION` and the WIT package to the next minor version; prove with failing test `registry::tests::contract_one_zero_module_still_resolves` and the `cargo semver-checks` job (additive only)
- [x] 3.6 Add `Notify::mark_subject_read` and `SubjectRead`, bound to the calling module; prove with failing test `ctx::tests::subject_read_is_bound_to_module_id`

## 15. `stube-notify`: crate, configuration and schema

Requires: core-foundation group 3 ("Configuration (`stube`)")

- [x] 15.2 Create `server/crates/stube-notify` (`kind = "core"`) with migration `0001_notify.sql` (`core.notifications`, `core.notification_preferences`, RLS through the core helpers only); prove with failing tests `migrations::tests::notification_rows_of_other_household_are_invisible_under_rls` (both tables) and the startup policy check passing

## 16. `stube-notify`: kinds, preferences resolution and `Notify::send`

Requires: authorization group 1 ("Contracts in stube-sdk"); jobs-and-events group 11 ("Event outbox")

- [x] 16.1 Collect the modules' `NotificationKind`s; prove with failing test `kinds::tests::categories_come_from_enabled_modules`
- [x] 16.2 Implement effective-channel resolution (override, else default); prove with failing tests `prefs::tests::default_channels_apply_without_override`, `prefs::tests::override_wins_over_default`, `prefs::tests::unknown_category_is_ignored_at_resolution`
- [x] 16.3 Implement `Notify::send` (validation, membership check, dedup, suppressed, row); prove with failing tests `send::tests::recipient_outside_household_is_refused`, `send::tests::all_channels_off_is_suppressed_and_writes_nothing`, `send::tests::duplicate_dedup_key_returns_existing_id`, `send::tests::same_key_other_recipient_is_stored`, `send::tests::rolled_back_transaction_leaves_no_row`, `send::tests::module_disabled_is_refused`
- [x] 16.4 Register the service in the server: provide `notify` and give each declaring module its bound handle, leaving `features.notifications` false (D13); prove with failing test `ctx::tests::declared_notify_has_a_provider`
- [x] 16.5 Implement `mark_subject_read`; prove with failing tests `send::tests::subject_read_marks_only_that_recipient_subject_and_module`, `send::tests::rolled_back_subject_read_leaves_it_unread`

## 17. `stube-notify`: list and detail over REST

Requires: api-gateway group 11 ("Sealed cursors (scope `server`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)")

- [x] 17.1 Register `GET /api/v1/notifications` (own rows only, sealed cursors, `unread_count`, live subject summary, actor name rule) and regenerate the OpenAPI document and Dart client; prove with failing tests `http::tests::member_lists_only_own_notifications`, `http::tests::other_household_notifications_are_excluded`, `http::tests::former_member_actor_has_no_name`, `http::tests::cursor_of_other_caller_is_validation_problem`, `http::tests::share_link_principal_is_403_forbidden`, `http::tests::instance_admin_token_is_household_required`, `http::tests::unauthenticated_is_401_problem`
- [x] 17.2 Hide a notification whose subject the caller cannot view or whose module is off, in the list and `unread_count` (D13); prove with failing tests `http::tests::unshared_subject_hides_an_earlier_item_its_title_and_its_count`, `http::tests::reshared_subject_shows_the_item_again`, `http::tests::disabled_module_hides_its_items`, `http::tests::hidden_rows_neither_shorten_a_page_nor_leave_a_cursor`, `http::tests::unread_count_checks_each_subject_once_and_stops_at_100`
- [x] 17.3 Register the MCP tool `core_list_notifications` (read-only, output untrusted) with its `ParityCase`, and the `ParityExemption`s of D13; prove with failing tests `parity::core_list_notifications_matches_rest`, `mcp::tests::agent_sees_only_its_accounts_notifications`, `mcp::tests::agent_does_not_see_a_hidden_item`

## 18. `stube-notify`: read and dismiss over REST

Requires: api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)")

- [x] 18.1 Register `POST /api/v1/notifications/read` and `DELETE /api/v1/notifications/{id}` with `Replay`, regenerating the client; prove with failing tests `http::tests::mark_selected_returns_updated_and_unread_count`, `http::tests::someone_elses_id_is_skipped`, `http::tests::hidden_item_is_skipped_and_its_dismissal_is_404`, `http::tests::two_selectors_is_validation_problem`, `http::tests::dismissing_another_members_notification_is_404`, `http::tests::retried_dismissal_replays_204`

## 22. `stube-notify`: retention and lifecycle

Requires: jobs-and-events group 6 ("Recurring jobs"); jobs-and-events group 15 ("Retention and purges"); identity group 27 ("Household, membership and token events")

- [x] 22.1 Implement recurring per-household `core.notify-prune`; prove with failing tests `lifecycle::tests::ninety_one_day_old_notification_is_pruned`, `lifecycle::tests::prune_deletes_at_most_one_thousand_rows_per_transaction`
- [x] 22.2 Implement subscriber `core.notify-member-removed` (notifications and preferences of that account in that household); prove with failing test `lifecycle::tests::removal_deletes_account_rows_in_that_household_only`
- [x] 22.3 Implement `core.notify-household-purge` (instance scope, deduplicated resumable batches), the module purge (`stube_notify::purge_module`, in the purge's transaction) and `core.notify-subject-deleted`; prove with failing tests `lifecycle::tests::household_purge_leaves_no_rows_even_after_interruption`, `lifecycle::tests::module_purge_removes_only_that_modules_kinds`, `lifecycle::tests::deleted_object_removes_notifications_about_it`

## 19. `stube-notify`: preferences

Requires: core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)")

- [x] 19.1 Register `GET` and `PATCH /api/v1/notifications/preferences` (resolved view, RFC 7396 patch with `null` reset, per household and account, `Replay`), regenerating the client; prove with failing tests `http::prefs::tests::defaults_for_a_new_member`, `http::prefs::tests::patch_turns_off_a_category`, `http::prefs::tests::a_channel_that_does_not_exist_is_a_validation_problem`, `http::prefs::tests::null_restores_the_default`, `http::prefs::tests::preferences_are_per_household`, `http::prefs::tests::patch_never_touches_another_accounts_row`, `http::prefs::tests::module_disabled_hides_its_categories`
- [x] 19.2 Contribute the `Exporter` writing `core/notification-preferences.json`; prove with failing test `export::tests::export_lists_overrides_without_titles`

## 32. Web: the notification list

The part of client-architecture group 35 that slice 1 needs.

- [x] 32.1 A bell, shown only with `features.notifications`, with the unread count and a list that loads on desktop load, when opened and when the page becomes visible: title, subject name, actor, open (marks read), mark all, dismiss, and a switch per category; prove with failing tests `tray.test.ts::lists_and_counts_unread`, `opens_the_subject_and_marks_read`, `refetches_when_the_page_becomes_visible`, `hidden_without_the_feature`, `shows_99_plus_from_100`, `switches_a_category_off`, and an axe check

## 33. Files: a folder was shared with you

The second sender. After both album notices.

Requires: photos-album-notices group 2.

- [x] 33.1 Files declares `notify` and the kind `files.folder-shared` and subscribes to `share.created` for folders (D13); prove with failing tests `notices::tests::share_with_account_notifies_that_account`, `group_share_notifies_others_not_the_sharer`, `recipient_who_cannot_view_gets_nothing`, `household_share_notifies_every_new_viewer`, `earlier_viewers_are_not_told`, `stored_text_has_no_names`, `redelivered_event_yields_one_notification`

## 34. The inbox in the Hub app

Decisions: design D13, "The Hub app". The Photos app gets no list. Three PRs.

- [x] 34.1 A bell in the top bar with the unread count, the list, opening a notice at its album or folder and marking it read, and the empty, failed, offline and too-old-server states; prove with failing tests `notifications_test.dart::the_bell_is_hidden_without_the_object`, `counts_at_start_and_on_return`, `shows_99_plus_from_100`, `notifications_page_test.dart::opening_the_list_marks_nothing_read`, `opens_an_album_and_marks_it_read`, `a_folder_opens_in_files`, `a_notice_that_is_gone_removes_its_row`, `notifications_page_test.dart::empty_and_offline`, `a_failed_next_page_is_the_one_retried`, `notifications_test.dart::a_failed_household_switch_keeps_the_bell`, `the_browser_keeps_the_whole_link`. The adapter over the generated operations is proved by `notifications_client_test.dart` and `app_root_test.dart::a_server_with_the_list_gets_a_bell_with_its_count`.
- [x] 34.2 Dismiss a notice and mark all read; prove with failing tests `dismiss_removes_the_row_and_its_count`, `mark_all_clears_the_count`, `a_failed_dismiss_keeps_the_row_and_says_so`, `a_page_read_across_a_dismiss_does_not_bring_it_back`. The adapter over the generated operations is proved by `notifications_client_test.dart`.
- [x] 34.3 A switch per category; prove with failing tests `turning_a_category_off_patches_only_it`, `a_failed_switch_reverts`, `a_switch_that_fails_after_going_back_still_says_so`, `a_switch_that_fails_after_sign_out_says_nothing`, `closing_the_list_closes_its_switches`. The adapter over the generated operations is proved by `notifications_client_test.dart`.

## 1. `http_outbound` contract in stube-sdk

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)")

- [ ] 1.1 Add `Hosts::matches` and `Hosts::validate` (exact and `*.<suffix>` patterns, A-label case-insensitive, IP literals only under `Any`); prove with failing tests `http_outbound::tests::suffix_wildcard_excludes_bare_suffix`, `http_outbound::tests::ip_literal_matches_only_any`, `http_outbound::tests::malformed_patterns_are_rejected` (scheme, path, port, interior wildcard, empty `Allow`). **Left after `calendar-ics-subscriptions` groups 1 and 2:** all host-pattern work; `Hosts::Allow` still stops startup.
- [ ] 1.2 **Left after `calendar-ics-subscriptions` group 1** (which added GET-only `OutboundRequest`/`OutboundResponse` with `host`/`EgressError`/`Reason` and bounded `Accept`): add `RequestOptions`, methods other than GET, headers and body to the request, and `From<EgressError> for Problem` per the problem-types table; prove with failing test `http_outbound::tests::egress_error_maps_to_problem_type_and_status` (table-driven over every variant).
- [ ] 1.3 **Left after `calendar-ics-subscriptions` groups 1 and 2:** bind the `ctx.http_outbound()` handle to the module id and prove `ctx::tests::http_outbound_handle_is_bound_to_module_id`. The trait, accessor, capability gate, `check`/`send`, WIT interface and contract 1.59 are built.
- [ ] 1.4 **Left:** validate declared `Hosts` patterns in the registry at startup; prove with failing test `registry::tests::malformed_host_pattern_fails_startup_naming_module`.

## 2. `mail` contract in stube-sdk

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)")

- [ ] 2.1 Add `NewMail`, `Recipient`, `MailError` and `From<MailError> for Problem`; prove with failing tests `mail::tests::mail_error_maps_to_problem_type_and_status` and `mail::tests::recipient_rejects_non_ascii_local_part_and_punycodes_domain`
- [ ] 2.2 Add `MailTemplate`, `TemplateVar` and the pure placeholder parser, validator and renderer (declared and used sets, subject without line breaks, `Url` variables only inside tags, HTML escaping, URL checks); prove with failing tests `mail::template::tests::undeclared_placeholder_is_rejected`, `mail::template::tests::unused_variable_is_rejected`, `mail::template::tests::text_variable_inside_attribute_is_rejected`, `mail::template::tests::html_escapes_text_values`, `mail::template::tests::javascript_url_is_rejected`, `mail::template::tests::subject_line_break_becomes_space`
- [ ] 2.3 Add the `Mail` trait, `ModuleCtx::mail()` gated by the `mail` capability, a `MailTemplate` contribution and its validator (module prefix, duplicates), and the `stube:core/mail` WIT interface; prove with failing tests `ctx::tests::mail_without_capability_is_capability_error`, `contributions::tests::template_with_foreign_prefix_fails_startup`, `contributions::tests::duplicate_template_id_fails_startup`

## 4. `stube-egress`: address policy

- [x] 4.1 Created `server/crates/stube-egress` (`kind = "core"`) and registered its service in the server and worker by `calendar-ics-subscriptions` group 2; `cargo build -p stube` and the architecture check pass.
- [ ] 4.2 **Left:** the full special-purpose table from design D2 and `classify(IpAddr)` with `classify`-shaped tests `address::tests::every_blocked_range_is_refused` (one case per row), `ipv4_mapped_and_compatible_use_embedded_address`, `nat64_6to4_teredo_are_refused`, `global_unicast_is_allowed` (for example `203.0.114.7`, `2606:4700::1111`). `calendar-ics-subscriptions` group 2 moved Identity's table and its `ipv4_mapped_and_cgnat_refused`, `own_networks_cover_the_lan`, `configured_networks_are_refused` tests, and added the process's own networks.
- [ ] 4.3 **Left:** per-request narrower ports (`options.ports` only as a subset) and `url_policy` tests named `http_is_refused_by_default`, `userinfo_is_refused`, `encoded_loopback_literals_are_refused`, `request_ports_can_only_narrow`. HTTPS-only, port 443, no userinfo and encoded loopback literals are covered now by `only_https_on_443_without_user_name` and `encoded_loopback_is_refused`.

## 5. `stube-egress`: guarded resolver and pinned connector

- [x] 5.1 The guarded resolver moved from Identity in `calendar-ics-subscriptions` group 2: one lookup per hop, disallowed answers dropped, `DestinationNotAllowed` when none remain; covered by `resolver::tests::resolver_refuses_private_answers_and_keeps_public_ones`, `egress::tests::only_a_checked_address_is_dialled` and `egress::tests::mixed_answers_never_fall_back_to_unchecked`.
- [ ] 5.2 **Left:** the `hyper-util` connector that also compares the established peer address before any request byte is written; prove `connector::tests::rebinding_second_answer_is_never_used` and `connector::tests::peer_mismatch_aborts_before_write` (local listener, zero bytes arrive). The checked resolver's address list is the connect list now.
- [ ] 5.3 **Left:** optional `extra_ca_file`, cookie-jar/set-cookie assertions and the tests named `client::tests::proxy_environment_is_ignored`, `client::tests::certificate_for_other_name_is_upstream_failed`, `client::tests::set_cookie_is_not_retained_or_returned`. Rustls, system roots, no proxies, `Accept-Encoding: identity` and no cookie jar are built now; covered by `egress::tests::proxy_variables_are_ignored` and `egress::tests::wrong_certificate_fails`.

## 6. `stube-egress`: requests, redirects and limits

- [ ] 6.1 **Left:** manifest allowlist enforcement, caller-set forbidden headers and the tests named `send::tests::host_outside_allowlist_fails_before_dns`, `send::tests::forbidden_header_is_refused`, `send::tests::user_agent_has_no_instance_url`. `send` exists for GET with the fixed `Stube/<version>` user agent, bounded `Accept` validation (control characters and length as `Reason::Header`, covered by `egress::tests::accept_control_and_overlong_are_refused_before_lookup`), and private addresses refused on every hop.
- [ ] 6.2 **Left:** method rewrite and body rules for `301`/`302`/`303`/`307`/`308`, origin-change credential stripping (a request has no credentials yet), a request-lowered redirect limit, and the tests named `redirect::tests::limit_exceeded_is_too_many_redirects`, `redirect::tests::redirect_to_private_address_is_refused`, `redirect::tests::authorization_is_dropped_on_origin_change`, `redirect::tests::downgrade_to_http_is_refused`, `redirect::tests::request_can_lower_redirect_limit_to_zero`. The GET loop exists now with at most three redirects, cross-host support, per-hop recheck, `http:` refusal, no `Referer`/earlier secrets and the last hop URL as the answering host; covered by `each_redirect_is_checked`, `fourth_redirect_is_refused`, `redirect_to_a_private_address_reaches_nobody`, `redirect_carries_nothing_of_the_first_address` and `answer_names_the_last_server`.
- [ ] 6.3 **Left:** `connect_timeout`, `max_request_bytes`, per-caller concurrency and `Busy`, and the tests named `limits::tests::declared_content_length_over_limit_fails_before_body`, `chunked_body_over_limit_is_aborted`, `slow_upstream_times_out`, `request_cannot_raise_timeout`, `concurrency_exhaustion_is_busy`, `other_callers_are_unaffected`. Total timeout and response size, checked against `Content-Length` and while streaming and lowered only by a request, exist now; covered by `announced_and_unannounced_size_end_at_the_limit`, `slow_answer_ends_in_time_over_all_redirects` and `a_request_only_lowers_limits`.

## 7. `stube-egress`: configuration, private allow-list, observability, wiring

Requires: core-foundation group 3 ("Configuration (`stube`)"); core-foundation group 15 ("Metrics and admin listener (`stube`)")

- [ ] 7.1 **Left:** configure limits, `schemes`, `ports`, `extra_ca_file` and register `private_allow`; prove with failing tests `config::tests::malformed_cidr_fails_naming_private_allow_index`, `config::tests::empty_callers_fails_startup`, `config::tests::unknown_key_fails_startup`. `[http_outbound] deny` is registered now; a malformed range stops startup (`malformed_deny_range_stops_the_start`) and `[identity] egress_deny` is added to the list (`identity_deny_list_counts_too`).
- [ ] 7.2 **Left:** all `private_allow` work and the tests named `allow::tests::listed_caller_reaches_lan_service`, `allow::tests::other_caller_is_still_refused`, `allow::tests::port_outside_entry_is_refused`, `allow::tests::neighbouring_range_is_refused`, `allow::tests::loopback_needs_explicit_entry`.
- [ ] 7.3 **Left:** spans with allowed fields, `stube_egress_*` metrics, blocked-reason metric and `Egress::for_core(component)`; prove `observability::tests::query_secret_is_not_recorded`, `observability::tests::blocked_reason_metric_increments`, `observability::tests::problem_does_not_echo_resolved_address`. The service is registered in the server and worker and `ctx.http_outbound()` works (`worker_gets_the_client_too`); no path, query, host or body is logged (`no_record_has_path_or_query`).

## 8. Identity uses `stube-egress`

Requires: identity group 11 ("Client ID Metadata Documents"); identity group 18 ("Federation login and linking")

- [ ] 8.1 Move identity's egress tests (`private_address_is_refused_before_connect`, `ipv4_mapped_and_cgnat_refused`) into `stube-egress` unchanged, where they fail until identity's guard logic is moved over with them, then switch the client-metadata fetch to `Egress::for_core("identity")` with `ports: [443]`, `max_redirects: 0`, 5 s, 5 KB; prove with `tests/cimd.rs::client_metadata_host_resolving_to_private_address_is_invalid_client`
- [ ] 8.2 Switch upstream discovery and JWKS fetches to the shared client and delete identity's `egress` module and its `reqwest` dependency; prove with failing tests `tests/federation.rs::upstream_discovery_to_private_address_is_refused` and `scripts/tests/test_check_architecture.py::test_identity_has_no_private_http_client`

## 9. `stube-mail`: configuration and SMTP transport

Requires: core-foundation group 3 ("Configuration (`stube`)")

- [ ] 9.1 Create `server/crates/stube-mail` (`kind = "core"`, dep `lettre` without default features), register `[mail]` (secret `password` with `_FILE`); prove with failing tests `config::tests::invalid_security_fails_naming_mail_security`, `config::tests::plaintext_remote_host_is_refused`, `config::tests::missing_from_with_host_fails_startup`, `config::tests::password_is_redacted_in_debug_and_errors`
- [ ] 9.2 Implement the transport (STARTTLS required, implicit TLS, plaintext only for loopback or `allow_plaintext`, `AUTH` only when encrypted, certificate validation, optional `ca_file`); prove with failing tests `transport::tests::missing_starttls_never_sends_credentials`, `transport::tests::implicit_tls_submits_message`, `transport::tests::certificate_for_other_name_fails`
- [ ] 9.3 Build RFC 5322 messages (single recipient, `From`, `Date`, `Message-ID`, `Auto-Submitted`, encoded subject, `multipart/alternative` UTF-8); prove with failing tests `message::tests::contains_text_and_html_alternatives_and_headers`, `message::tests::non_ascii_subject_is_rfc2047_encoded`, `message::tests::subject_line_break_does_not_inject_header`

## 10. `stube-mail`: templates

- [ ] 10.1 Collect and validate `MailTemplate` contributions at startup and register the core templates `core.invitation`, `core.notification`, `core.test` with the fixed HTML layout; prove with failing tests `templates::tests::core_templates_pass_validation`, `templates::tests::invitation_html_escapes_household_name`, `templates::tests::invitation_text_and_html_carry_the_same_link`
- [ ] 10.2 Render at delivery from sealed variables; prove with failing tests `render::tests::missing_variable_is_invalid_variables`, `render::tests::extra_variable_is_invalid_variables`, `render::tests::url_variable_with_userinfo_is_rejected`

## 11. `stube-mail`: outbox, enqueue and rate limits

Requires: core-foundation group 10 ("Sealing (`stube-sdk`, `stube-db`)"); jobs-and-events group 3 ("Enqueue, dedup and fairness")

- [ ] 11.1 Add migration `0001_mail.sql` (`core.mail_outbox`, indexes, RLS through the core helpers only); prove with failing tests `migrations::tests::outbox_rows_of_other_household_are_invisible_under_rls`, `migrations::tests::instance_scope_can_delete_but_not_insert` and the startup policy check passing
- [ ] 11.2 Implement `Mail::enqueue` (validation, sealed recipient and variables, `recipient_hash`, dedup, job in the same transaction, `NotConfigured`); prove with failing tests `enqueue::tests::rolled_back_transaction_queues_nothing`, `enqueue::tests::content_is_not_readable_from_the_database`, `enqueue::tests::same_dedup_key_returns_existing_id`, `enqueue::tests::unconfigured_instance_is_not_configured_problem`
- [ ] 11.3 Implement household and recipient rate limits with `Retry-After`; prove with failing tests `limits::tests::household_limit_refuses_the_hundred_and_first`, `limits::tests::recipient_limit_refuses_the_sixth`, `limits::tests::rate_limited_maps_to_429_with_retry_after`

## 12. `stube-mail`: delivery, retries, pacing and lifecycle

Requires: jobs-and-events group 4 ("Claim, leases and fencing"); jobs-and-events group 5 ("Retries, dead letters, cancellation, prune"); jobs-and-events group 6 ("Recurring jobs")

- [ ] 12.1 Implement job `core.mail-send` with classification (`2xx` sent, `4xx` and connection errors retry, `5xx` and auth permanent, exhaustion), wiping sealed content with the status; prove with failing tests `delivery::tests::transient_failure_then_success_is_sent_after_two_attempts`, `delivery::tests::permanent_rejection_is_failed_without_retry`, `delivery::tests::retries_exhausted_after_six_attempts`, `delivery::tests::sealed_content_is_cleared_when_sent`, `delivery::tests::auth_failure_does_not_log_password`
- [ ] 12.2 Implement in-process pacing (`send_per_minute`); prove with failing test `delivery::tests::two_hundred_messages_never_exceed_sixty_per_minute`
- [ ] 12.3 Implement recurring `core.mail-prune` and the household purge subscriber `core.mail-household-purge` (instance scope, resumable batches); prove with failing tests `lifecycle::tests::finished_rows_are_deleted_after_retention`, `lifecycle::tests::household_purge_leaves_no_rows_and_resumes`

## 13. `stube-mail`: admin REST

Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)")

- [ ] 13.1 Register `GET /api/v1/admin/mail` (instance admin, no credentials, 24-hour counts); prove with failing tests `http::tests::status_has_no_password`, `http::tests::member_is_403_forbidden_problem`, `http::tests::no_mcp_tool_exposes_mail_admin`
- [ ] 13.2 Register `POST /api/v1/admin/mail/test` (step-up, caller's own verified address only, synchronous, `Replay`); prove with failing tests `http::tests::test_mail_needs_step_up`, `http::tests::test_mail_rejects_body_address`, `http::tests::admin_without_verified_email_is_409_conflict`, `http::tests::relay_refusal_is_502_delivery_failed_connect`, `http::tests::unconfigured_is_503_not_configured`, `http::tests::retried_test_sends_once`

## 14. Identity: `AccountContacts` and invitation email

Requires: identity group 2 ("Accounts, household settings and memberships storage"); identity group 22 ("`/api/v1/household`: household, members, invitations")

- [ ] 14.1 Implement `AccountContacts` in `stube-identity` (display name, verified email only, read in an `InstanceTx`) and register it as a service; prove with failing tests `tests/contacts.rs::unverified_email_is_not_returned` and `tests/contacts.rs::unknown_account_is_none`
- [ ] 14.2 Accept `email` on `POST /api/v1/household/invitations`, enqueue `core.invitation` in the invitation's transaction, return `email: "queued"`, create nothing on `mail:not-configured`; prove with failing tests `tests/api_invitations.rs::invitation_with_email_queues_one_mail`, `tests/api_invitations.rs::guest_cannot_invite_with_email`, `tests/api_invitations.rs::unconfigured_mail_creates_no_invitation`, `tests/api_invitations.rs::invalid_email_points_at_email_field`, `tests/api_invitations.rs::retried_creation_sends_one_mail`, `tests/api_invitations.rs::link_is_absent_from_job_payloads`, `tests/api_invitations.rs::recipient_limit_is_429_with_retry_after`

## 20. `stube-notify`: MCP tools and parity

Requires: mcp-host group 5 ("Tool pipeline"); mcp-host group 6 ("Core tools and parity harness"); mcp-host group 10 ("Idempotency over MCP")

- [ ] 20.1 Register `core_mark_notifications_read`, `core_get_notification_preferences` and `core_update_notification_preferences` with `ParityCase`s and remove their exemptions; prove with failing tests `parity::core_mark_notifications_read_matches_rest`, `parity::core_get_notification_preferences_matches_rest`, `parity::core_update_notification_preferences_matches_rest`, `mcp::tests::agent_without_core_write_cannot_mark_read`

## 21. `stube-notify`: derived notifications

Requires: authorization group 13 ("CloudEvents for sharing"); jobs-and-events group 13 ("Router and delivery lanes"); identity group 27 ("Household, membership and token events")

- [ ] 21.3 Implement subscriber `core.notify-member-joined` (managers except the new member); prove with failing tests `derive::tests::owners_and_admins_learn_of_new_member`, `derive::tests::members_and_guests_are_not_notified`, `derive::tests::new_member_is_not_notified_of_own_join`

## 23. Web Push: encryption and VAPID signing

- [ ] 23.1 Implement RFC 8291 `aes128gcm` encryption (fresh keys and salt per message, single record, 2048-byte cap); prove with failing tests `webpush::crypto::tests::rfc8291_appendix_vector_matches`, `webpush::crypto::tests::two_messages_use_different_salts_and_keys`, `webpush::crypto::tests::oversized_body_is_truncated_to_cap`
- [ ] 23.2 Implement VAPID JWT signing and the `Authorization` header with per-audience caching (RFC 8292); prove with failing tests `webpush::vapid::tests::rfc8292_example_token_verifies`, `webpush::vapid::tests::claims_use_endpoint_origin_and_contact`, `webpush::vapid::tests::exp_is_at_most_twelve_hours_ahead`

## 24. Web Push: keys, discovery and subscription REST

Requires: core-foundation group 10 ("Sealing (`stube-sdk`, `stube-db`)"); core-foundation group 13 ("Discovery (`stube`, `clients/packages/stube_core`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)")

- [ ] 24.1 Generate and persist the VAPID key pair sealed in `core.push_vapid` when enabled; publish the `notifications` discovery object (`href`, and `web_push` only when enabled); prove with failing tests `vapid_store::tests::key_persists_across_restart`, `vapid_store::tests::private_key_is_not_readable_from_the_database`, `discovery::tests::web_push_absent_when_disabled`, `discovery::tests::web_push_present_with_public_key_when_enabled`
- [ ] 24.2 Register `POST /api/v1/notifications/push/subscriptions` (validation with JSON Pointers, host allowlist, key checks, limit, 200/201, sealed storage, `Replay`); prove with failing tests `http::push::tests::registers_browser_and_hides_keys`, `http::push::tests::same_endpoint_updates_and_answers_200`, `http::push::tests::host_outside_allowlist_points_at_endpoint`, `http::push::tests::plain_http_and_userinfo_are_refused`, `http::push::tests::invalid_keys_point_at_key_fields`, `http::push::tests::eleventh_subscription_is_subscription_limit`, `http::push::tests::disabled_instance_is_503_not_configured`, `http::push::tests::retried_registration_creates_one`, `http::push::tests::share_link_principal_is_403_forbidden`, `http::push::tests::fcm_registration_token_is_refused`
- [ ] 24.3 Register `GET /api/v1/notifications/push/subscriptions` and `DELETE …/{id}` (own only); prove with failing tests `http::push::tests::lists_only_own_subscriptions`, `http::push::tests::deleting_another_members_subscription_is_404`, `http::push::tests::retried_delete_replays_204`, `http::push::tests::no_mcp_tool_exposes_push_subscriptions`

## 25. Delivery fan-out

Requires: jobs-and-events group 4 ("Claim, leases and fencing"); jobs-and-events group 5 ("Retries, dead letters, cancellation, prune")

- [ ] 25.1 Implement job `core.notify-deliver` (membership recheck, per-account push throttle, one `core.push-send` per subscription, email channel through `AccountContacts` and `Mail::enqueue`, open links, skip counters); prove with failing tests `deliver::tests::removed_member_gets_nothing`, `deliver::tests::push_throttle_keeps_in_app_row_and_queues_no_push`, `deliver::tests::verified_address_queues_one_email_with_open_link`, `deliver::tests::unverified_address_skips_email_and_counts_it`, `deliver::tests::unconfigured_mail_skips_email_but_push_runs`, `deliver::tests::notification_without_subject_links_to_tray`

## 26. Web Push sending

Requires: jobs-and-events group 4 ("Claim, leases and fencing"); jobs-and-events group 5 ("Retries, dead letters, cancellation, prune")

- [ ] 26.1 Implement job `core.push-send` (allowlist and expiry recheck, payload with `push_preview`, egress call with pinned options, response table, per-subscription retry); prove with failing tests `push_send::tests::headers_carry_ttl_urgency_and_vapid`, `push_send::tests::status_201_records_success`, `push_send::tests::status_410_deletes_subscription`, `push_send::tests::status_429_honours_retry_after`, `push_send::tests::fifth_consecutive_403_deletes_subscription`, `push_send::tests::redirect_is_not_followed`, `push_send::tests::host_removed_from_allowlist_deletes_without_sending`, `push_send::tests::expired_subscription_is_deleted_unsent`, `push_send::tests::preview_off_sends_generic_title_and_empty_body`, `push_send::tests::one_failing_endpoint_does_not_resend_the_other`
- [ ] 26.2 Prove UnifiedPush compatibility and the egress guard end to end with a local distributor; prove with failing tests `push_send::tests::operator_listed_distributor_receives_standard_message`, `push_send::tests::lan_distributor_needs_private_allow_entry`, `push_send::tests::allowed_host_resolving_to_private_address_is_deleted`

## 27. Per-recipient event stream end to end

Requires: jobs-and-events group 18 ("SSE resume, reset and CloudEvents"); authorization group 1 ("Contracts in stube-sdk")

- [ ] 27.1 Add `tests/notification_stream.rs` driving the real SSE hub with two members; prove with failing tests `notification_stream::recipient_receives_created_event_within_one_second`, `notification_stream::other_member_receives_nothing`, `notification_stream::created_event_data_has_no_text`, `notification_stream::read_state_propagates_to_second_device`, `notification_stream::removed_member_stream_closes_and_receives_nothing_more`

## 28. OpenAPI and Dart client

Requires: api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)"); core-foundation group 22 ("OpenAPI and Dart client")

- [ ] 28.1 Regenerate the Dart client from the OpenAPI document (notifications, preferences, push subscriptions, admin mail) and extend `ServerInfo` with the `notifications` discovery object; prove with failing test `clients/packages/stube_core/test/server_info_test.dart::parses_notifications_and_web_push_key` and `make dart-check` passing

## 29. Skills and operator documentation

- [ ] 29.1 Update `.claude/skills/stube-module/SKILL.md` (declaring `notify`, `mail`, `http_outbound`, sending a notification, queuing a mail in the same transaction, allowlist patterns, contributing `NotificationKind` and `MailTemplate`) and `.claude/skills/verify/SKILL.md` (a loopback SMTP sink, a loopback push endpoint with a `private_allow` entry, exercising invitations with email and a Web Push delivery); verify by reading the rendered skills and running the verify steps once
- [ ] 29.2 Document `[mail]`, `[notify]`, `[notify.web_push]` and `[http_outbound]` (including `private_allow`) in the configuration reference and the operator notes in `docs/`; verify by reading the rendered page against the configuration tables in design D12

## 30. Integration check

- [ ] 30.1 Add `server/crates/stube/tests/notifications_outbound.rs`: a fake module declaring `notify`, `mail` and `http_outbound(Allow)` plus two members; assert a share produces an in-app notification, an event for the recipient only, an email in the SMTP sink and a push at a loopback endpoint; assert an internal-address fetch is refused and a removed member receives nothing; verify the test passes
- [ ] 30.2 Run `make check` and the project `verify` skill; both pass
