# Tasks

Each numbered group is one PR of under ~500 changed lines. Write the named test first and watch it fail. Database tests use the `stube-db` testcontainers support; egress tests use local listeners and a test resolver, never the internet; mail tests use an in-process SMTP sink. This change follows the eight core changes (and lands before any module that declares `notify`, `mail` or `http_outbound`), so `Requires:` lines cite core groups by number and exact title. Groups 1 to 3 touch only `stube-sdk`; groups 4 to 8 are `http_outbound`, 9 to 14 `mail`, 15 to 25 `notify` and Web Push. Migrations are forward-only and schema-only; there are no down migrations.

## Phase 1: the in-app inbox (design D13)

Build these first, one pull request each, stacked and under about 500 changed lines. Within a group, leave out what design D13 lists as out, and the tests that only prove it.

1. Contract: 3.1, 3.2, 3.3 and, for `notify` only, 3.4 and 3.5. `Channels` is `in_app` only.
2. Crate, schema and send: 15.1 without config, 15.2 without the push and VAPID tables and the channel columns, 16.1 without core kinds, 16.2, 16.3 without the delivery job.
3. Read side: 17.1, 17.2, 18.1.
4. Preferences and tools: 19.1, 19.2, 20.1, 20.2.
5. Lifecycle, stream and client: 22.1, 22.2, 22.3, 27.1, 28.1, and the `stube-module` part of 29.1.
6. Web tray: client-architecture group 35 without Web Push.

The Photos notice (`photos-album-notices`) follows the tray and turns `features.notifications` on. Task 30.2 applies to each pull request.

## 1. `http_outbound` contract in stube-sdk

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)")

- [ ] 1.1 Add `Hosts::matches` and `Hosts::validate` (exact and `*.<suffix>` patterns, A-label case-insensitive, IP literals only under `Any`); prove with failing tests `http_outbound::tests::suffix_wildcard_excludes_bare_suffix`, `http_outbound::tests::ip_literal_matches_only_any`, `http_outbound::tests::malformed_patterns_are_rejected` (scheme, path, port, interior wildcard, empty `Allow`)
- [ ] 1.2 Add `OutboundRequest`, `RequestOptions`, `OutboundResponse`, `EgressError` (all `#[non_exhaustive]`) and `From<EgressError> for Problem` per the problem-types table; prove with failing test `http_outbound::tests::egress_error_maps_to_problem_type_and_status` (table-driven over every variant)
- [ ] 1.3 Add the `HttpOutbound` trait and `ModuleCtx::http_outbound()` gated by the declared capability, plus the `stube:core/http-outbound` WIT interface in the crate docs; prove with failing tests `ctx::tests::http_outbound_without_capability_is_capability_error` and `ctx::tests::http_outbound_handle_is_bound_to_module_id`
- [ ] 1.4 Validate declared `Hosts` patterns in the registry at startup; prove with failing test `registry::tests::malformed_host_pattern_fails_startup_naming_module`

## 2. `mail` contract in stube-sdk

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)")

- [ ] 2.1 Add `NewMail`, `Recipient`, `MailError` and `From<MailError> for Problem`; prove with failing tests `mail::tests::mail_error_maps_to_problem_type_and_status` and `mail::tests::recipient_rejects_non_ascii_local_part_and_punycodes_domain`
- [ ] 2.2 Add `MailTemplate`, `TemplateVar` and the pure placeholder parser, validator and renderer (declared and used sets, subject without line breaks, `Url` variables only inside tags, HTML escaping, URL checks); prove with failing tests `mail::template::tests::undeclared_placeholder_is_rejected`, `mail::template::tests::unused_variable_is_rejected`, `mail::template::tests::text_variable_inside_attribute_is_rejected`, `mail::template::tests::html_escapes_text_values`, `mail::template::tests::javascript_url_is_rejected`, `mail::template::tests::subject_line_break_becomes_space`
- [ ] 2.3 Add the `Mail` trait, `ModuleCtx::mail()` gated by the `mail` capability, a `MailTemplate` contribution and its validator (module prefix, duplicates), and the `stube:core/mail` WIT interface; prove with failing tests `ctx::tests::mail_without_capability_is_capability_error`, `contributions::tests::template_with_foreign_prefix_fails_startup`, `contributions::tests::duplicate_template_id_fails_startup`

## 3. `notify` contract, reserved ids and core capabilities

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)"); core-foundation group 6 ("Principal, TxScope and ModuleCtx (`stube-sdk`)")

- [ ] 3.1 Add `NotificationKind`, `Channels`, `Urgency`, `NewNotification`, `SendOutcome`, `NotifyError`, `Contact` and `From<NotifyError> for Problem`; prove with failing tests `notify::tests::title_over_120_chars_is_invalid` and `notify::tests::notify_error_maps_to_problem_type_and_status`
- [ ] 3.2 Add the `Notify` and `AccountContacts` traits, `ModuleCtx::notify()` bound to the calling module and gated by `notify`, and the `stube:core/notify` WIT interface; prove with failing tests `ctx::tests::notify_without_capability_is_capability_error` and `ctx::tests::notify_handle_is_bound_to_module_id`
- [ ] 3.3 Add the `NotificationKind` validator (module prefix, `core.*` only from the core, `ttl` between 1 minute and 28 days, category agreement on title and defaults); prove with failing tests `contributions::tests::notification_kind_with_foreign_prefix_fails_startup`, `contributions::tests::category_with_disagreeing_defaults_fails_startup`, `contributions::tests::ttl_below_one_minute_fails_startup`
- [ ] 3.4 Reserve the module ids `egress`, `mail`, `notify`, declare `HttpOutbound(Any)`, `Notify` and `Mail` on `CoreModule`, and mark the three capabilities as provided (only `scratch` stays reserved); prove with failing tests `registry::tests::reserved_notification_namespaces_are_rejected_as_module_ids` and `registry::tests::declared_notify_mail_http_outbound_have_providers`
- [ ] 3.5 Move `MODULE_CONTRACT_VERSION` and the WIT package to the next minor version; prove with failing test `registry::tests::contract_one_zero_module_still_resolves` and the `cargo semver-checks` job (additive only)

## 4. `stube-egress`: address policy

- [ ] 4.1 Create `server/crates/stube-egress` (`kind = "core"`, deps `ipnet`, `idna`) wired into `CoreModule`; verify `cargo build -p stube` and `make check` (architecture check) pass
- [ ] 4.2 Implement the special-purpose address table and `classify(IpAddr)`; prove with failing tests `address::tests::every_blocked_range_is_refused` (one case per row of design D2), `address::tests::ipv4_mapped_and_compatible_use_embedded_address`, `address::tests::nat64_6to4_teredo_are_refused`, `address::tests::global_unicast_is_allowed` (for example `203.0.114.7`, `2606:4700::1111`)
- [ ] 4.3 Implement the URL policy (scheme, port subset, userinfo, host normalization of decimal, octal, hexadecimal and shortened IPv4 literals); prove with failing tests `url_policy::tests::http_is_refused_by_default`, `url_policy::tests::userinfo_is_refused`, `url_policy::tests::encoded_loopback_literals_are_refused` (`2130706433`, `0x7f.1`, `[::ffff:127.0.0.1]`), `url_policy::tests::request_ports_can_only_narrow`

## 5. `stube-egress`: guarded resolver and pinned connector

- [ ] 5.1 Implement the guarded resolver (one lookup per hop, drop disallowed answers, `DestinationNotAllowed` when none remain); prove with failing tests `resolver::tests::private_answer_is_refused_before_connect`, `resolver::tests::mixed_answers_keep_only_allowed_addresses`, `resolver::tests::single_lookup_per_hop` (counting test resolver)
- [ ] 5.2 Implement the `hyper-util` connector that connects only to the checked list and verifies the peer address before any request byte is written; prove with failing tests `connector::tests::rebinding_second_answer_is_never_used`, `connector::tests::peer_mismatch_aborts_before_write` (local listener, assertion that zero bytes arrived)
- [ ] 5.3 Build the client with rustls (`webpki-roots`, optional `extra_ca_file`), no proxy variables, `Accept-Encoding: identity` and no cookie jar; prove with failing tests `client::tests::proxy_environment_is_ignored`, `client::tests::certificate_for_other_name_is_upstream_failed`, `client::tests::set_cookie_is_not_retained_or_returned`

## 6. `stube-egress`: requests, redirects and limits

- [ ] 6.1 Implement `send` with manifest allowlist enforcement, header restrictions and the default `User-Agent`; prove with failing tests `send::tests::host_outside_allowlist_fails_before_dns`, `send::tests::forbidden_header_is_refused`, `send::tests::user_agent_has_no_instance_url`
- [ ] 6.2 Implement manual redirects (per-hop revalidation, limit, method rewrite, origin-change header stripping, https-to-http refusal); prove with failing tests `redirect::tests::limit_exceeded_is_too_many_redirects`, `redirect::tests::redirect_to_private_address_is_refused`, `redirect::tests::authorization_is_dropped_on_origin_change`, `redirect::tests::downgrade_to_http_is_refused`, `redirect::tests::request_can_lower_redirect_limit_to_zero`
- [ ] 6.3 Implement size, time and concurrency limits that requests may only lower; prove with failing tests `limits::tests::declared_content_length_over_limit_fails_before_body`, `limits::tests::chunked_body_over_limit_is_aborted`, `limits::tests::slow_upstream_times_out`, `limits::tests::request_cannot_raise_timeout`, `limits::tests::concurrency_exhaustion_is_busy`, `limits::tests::other_callers_are_unaffected`

## 7. `stube-egress`: configuration, private allow-list, observability, wiring

Requires: core-foundation group 3 ("Configuration (`stube`)"); core-foundation group 15 ("Metrics and admin listener (`stube`)")

- [ ] 7.1 Register `[http_outbound]` (limits, `schemes`, `ports`, `extra_ca_file`, `private_allow`); prove with failing tests `config::tests::malformed_cidr_fails_naming_private_allow_index`, `config::tests::empty_callers_fails_startup`, `config::tests::unknown_key_fails_startup`
- [ ] 7.2 Apply `private_allow` per caller and port (no neighbours, loopback only when contained); prove with failing tests `allow::tests::listed_caller_reaches_lan_service`, `allow::tests::other_caller_is_still_refused`, `allow::tests::port_outside_entry_is_refused`, `allow::tests::neighbouring_range_is_refused`, `allow::tests::loopback_needs_explicit_entry`
- [ ] 7.3 Add spans (host only, never path or query), `stube_egress_*` metrics and `Egress::for_core(component)`; register the service and `ctx.http_outbound()`; prove with failing tests `observability::tests::query_secret_is_not_recorded`, `observability::tests::blocked_reason_metric_increments`, `observability::tests::problem_does_not_echo_resolved_address`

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

## 15. `stube-notify`: crate, configuration and schema

Requires: core-foundation group 3 ("Configuration (`stube`)")

- [ ] 15.1 Create `server/crates/stube-notify` (`kind = "core"`, deps `p256`, `hkdf`, `aes-gcm`, `jsonwebtoken`), register `[notify]` and `[notify.web_push]`; prove with failing tests `config::tests::retention_below_seven_days_fails_naming_key`, `config::tests::web_push_without_contact_fails_naming_key`, `config::tests::unknown_key_fails_startup`
- [ ] 15.2 Add migration `0001_notify.sql` (`core.notifications`, `core.notification_preferences`, `core.push_subscriptions`, `core.push_vapid`, indexes; RLS through the core helpers only); prove with failing tests `migrations::tests::notification_rows_of_other_household_are_invisible_under_rls` (all three tenant tables), `migrations::tests::instance_scope_can_delete_but_not_insert`, `migrations::tests::vapid_row_is_single_and_instance_scope` and the startup policy check passing

## 16. `stube-notify`: kinds, preferences resolution and `Notify::send`

Requires: authorization group 1 ("Contracts in stube-sdk"); jobs-and-events group 11 ("Event outbox")

- [ ] 16.1 Collect `NotificationKind`s, contribute the core kinds `core.share-received` and `core.member-joined`, the `core/notification` authorization type (`recipient`, `view`) and the three `EventType`s (`client_visible`, `read_permission = view`); prove with failing tests `kinds::tests::core_kinds_have_documented_defaults`, `kinds::tests::notification_type_grants_view_to_recipient_only`
- [ ] 16.2 Implement effective-channel resolution (override, else default); prove with failing tests `prefs::tests::default_channels_apply_without_override`, `prefs::tests::override_wins_over_default`, `prefs::tests::unknown_category_is_ignored_at_resolution`
- [ ] 16.3 Implement `Notify::send` (validation, membership check, dedup, suppressed, row, tuple with expiry, `created` event, delivery job); prove with failing tests `send::tests::recipient_outside_household_is_refused`, `send::tests::all_channels_off_is_suppressed_and_writes_nothing`, `send::tests::push_only_stores_row_without_event_or_tuple`, `send::tests::duplicate_dedup_key_returns_existing_id`, `send::tests::same_key_other_recipient_is_stored`, `send::tests::rolled_back_transaction_leaves_no_row_event_or_job`, `send::tests::module_disabled_is_refused`

## 17. `stube-notify`: list and detail over REST

Requires: api-gateway group 11 ("Sealed cursors (scope `server`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)")

- [ ] 17.1 Register `GET /api/v1/notifications` and `GET /api/v1/notifications/{id}` (own rows only, sealed cursors, `unread_count`, subject rendering through object resolution with `check_batch`, actor name rule); prove with failing tests `http::tests::member_lists_only_own_notifications`, `http::tests::other_household_notifications_are_excluded`, `http::tests::former_member_actor_has_no_name`, `http::tests::cursor_of_other_caller_is_validation_problem`, `http::tests::other_members_notification_is_404_not_found`, `http::tests::share_link_principal_is_403_forbidden`, `http::tests::instance_admin_token_is_household_required`, `http::tests::unauthenticated_is_401_problem`

- [ ] 17.2 Hide a notification whose subject the caller cannot view or whose module is off, in the list, `unread_count`, detail, mark-read and dismissal (D13); prove with failing tests `http::tests::unshared_subject_hides_the_item_and_its_count`, `http::tests::hidden_item_is_404_on_detail_and_dismissal`, `http::tests::mark_read_skips_hidden_items`, `http::tests::reshared_subject_shows_the_item_again`, `http::tests::disabled_module_hides_its_items`

## 18. `stube-notify`: read and dismiss over REST

Requires: api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)")

- [ ] 18.1 Register `POST /api/v1/notifications/read` and `DELETE /api/v1/notifications/{id}` with `Replay`, tuple removal and the `read` and `dismissed` events; prove with failing tests `http::tests::mark_selected_returns_updated_and_unread_count`, `http::tests::someone_elses_id_is_skipped`, `http::tests::two_selectors_is_validation_problem`, `http::tests::retried_mark_read_emits_one_event`, `http::tests::marking_read_again_publishes_nothing`, `http::tests::dismissing_another_members_notification_is_404`, `http::tests::retried_dismissal_replays_204`

## 19. `stube-notify`: preferences

Requires: core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)")

- [ ] 19.1 Register `GET` and `PATCH /api/v1/notifications/preferences` (resolved view, RFC 7396 patch with `null` reset, per household and account, `Replay`); prove with failing tests `http::prefs::tests::defaults_for_a_new_member`, `http::prefs::tests::patch_turns_off_one_channel_and_reports_source_user`, `http::prefs::tests::null_restores_the_default`, `http::prefs::tests::unknown_category_points_at_pointer`, `http::prefs::tests::preferences_are_per_household`, `http::prefs::tests::patch_never_touches_another_accounts_row`, `http::prefs::tests::retried_patch_applies_once`, `http::prefs::tests::module_disabled_hides_its_categories`
- [ ] 19.2 Contribute the `Exporter` writing `core/notification-preferences.json`; prove with failing test `export::tests::export_lists_overrides_without_titles_or_endpoints`

## 20. `stube-notify`: MCP tools and parity

Requires: mcp-host group 5 ("Tool pipeline"); mcp-host group 6 ("Core tools and parity harness"); mcp-host group 10 ("Idempotency over MCP")

- [ ] 20.1 Register `core_list_notifications` (read-only, output untrusted) and `core_mark_notifications_read` as `ToolSpec`s with `ParityCase`s; prove with failing tests `parity::core_list_notifications_matches_rest`, `parity::core_mark_notifications_read_matches_rest`, `mcp::tests::agent_without_core_write_cannot_mark_read`, `mcp::tests::agent_sees_only_its_accounts_notifications`, `mcp::tests::retried_mark_read_applies_once`
- [ ] 20.2 Register `core_get_notification_preferences` and `core_update_notification_preferences` with `ParityCase`s, and `ParityExemption`s with reasons for dismissal, push subscriptions and the mail admin routes; prove with failing tests `parity::core_get_notification_preferences_matches_rest`, `parity::core_update_notification_preferences_matches_rest`, `mcp::tests::agent_without_core_write_cannot_update_preferences` and the parity coverage test passing

## 21. `stube-notify`: derived notifications

Requires: authorization group 13 ("CloudEvents for sharing"); jobs-and-events group 13 ("Router and delivery lanes"); identity group 27 ("Household, membership and token events")

- [ ] 21.1 Add `actor` to the `dev.stube.core.share.created` event data in authorization's sharing service (additive); prove with failing test `tests/sharing_events.rs::share_created_event_carries_actor`
- [ ] 21.2 Implement subscriber `core.notify-share-created` (account and group recipients, sharer excluded, intersect with `list_subjects(object, "view")`, titles through `ObjectResolver`, `dedup_key` = share id, whole-household shares notify nobody); prove with failing tests `derive::tests::share_with_account_notifies_that_account`, `derive::tests::group_share_notifies_other_members_not_the_sharer`, `derive::tests::recipient_who_cannot_view_gets_nothing`, `derive::tests::household_wide_share_notifies_nobody`, `derive::tests::redelivered_event_yields_one_notification`, `derive::tests::group_expansion_accepts_member_relation` (first test: proves `list_subjects` accepts `member`; drop the group case if it fails)
- [ ] 21.3 Implement subscriber `core.notify-member-joined` (managers except the new member); prove with failing tests `derive::tests::owners_and_admins_learn_of_new_member`, `derive::tests::members_and_guests_are_not_notified`, `derive::tests::new_member_is_not_notified_of_own_join`

## 22. `stube-notify`: retention and lifecycle

Requires: jobs-and-events group 6 ("Recurring jobs"); jobs-and-events group 15 ("Retention and purges"); identity group 27 ("Household, membership and token events")

- [ ] 22.1 Implement recurring per-household `core.notify-prune`; prove with failing tests `lifecycle::tests::ninety_one_day_old_notification_is_pruned`, `lifecycle::tests::prune_deletes_at_most_one_thousand_rows_per_transaction`
- [ ] 22.2 Implement subscriber `core.notify-member-removed` (notifications, preferences, subscriptions, tuples of that account in that household); prove with failing tests `lifecycle::tests::removal_deletes_account_rows_in_that_household_only`, `lifecycle::tests::queued_push_for_removed_member_sends_nothing`
- [ ] 22.3 Implement `core.notify-household-purge` (instance scope, deduplicated resumable batches), `core.notify-module-purge` and `core.notify-subject-deleted`; prove with failing tests `lifecycle::tests::household_purge_leaves_no_rows_even_after_interruption`, `lifecycle::tests::module_purge_removes_only_that_modules_kinds`, `lifecycle::tests::deleted_object_removes_notifications_about_it`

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
