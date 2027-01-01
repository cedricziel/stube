# Tasks

Each `##` group is one PR (< ~500 changed lines). This is change 4; groups 1–12 need only core-foundation, api-gateway and identity. Groups with a `Requires:` line wait for the named group of a later change (design D15). Every task starts with the named test failing.

## 1. Contracts in stube-sdk

- [x] 1.1 Add `AuthzTypeDef` (`#[non_exhaustive]`, a `Contribution` type), `RelationDef`, `SubjectType`, `PermissionDef`, `Term` (`Ref`, `Arrow`, `Household`), `ShareRole` and the builder parsing `"rel"`, `"rel->perm"` and `"household:perm"`; test first: `stube-sdk` `authz::tests::builder_parses_union_with_arrow_and_household` and `builder_rejects_malformed_term` (`"parent->"`).
- [x] 1.2 Add `ObjectRef`/`SubjectRef` with conversion from and to `GlobalId`; test first: `authz::tests::object_ref_round_trips_global_id` and `rejects_non_global_id`.
- [x] 1.3 Add the `Authz` trait (`BoxFuture`, `&mut HouseholdTx`, including `check_batch`, `access`, `remove_object`, `acl_epoch`), `LinkTokenIssuer`, `TupleWrite`, `ListedObjects`, `Access`, `AuthzError`, `ModuleCtx::authz()` gated by the `authz` capability, and `server/crates/stube-sdk/wit/authz.wit` from design D1; test first: `authz::tests::access_maps_to_problem_types` and `ctx::tests::authz_without_capability_is_error`.

## 2. Schema compiler, built-ins and configuration

- [x] 2.1 Create crate `stube-authz` with `schema::compile(contributions) -> CompiledSchema`, namespacing types by module id; test first: `schema::tests::module_type_is_namespaced` and `module_cannot_declare_core_type`.
- [x] 2.2 Implement every startup validation rule of design D2, collecting all errors; test first: `rejects_arrow_through_permission`, `rejects_computed_cycle`, `rejects_relation_permission_name_clash`, `rejects_unknown_ref`, `rejects_share_roles_without_share_permission`, `rejects_arrow_target_missing_on_subject_type`, `rejects_unsupported_userset_subject`, `rejects_household_term_naming_unknown_permission`, `rejects_duplicate_type`, `rejects_type_name_that_is_not_a_global_id_segment`, `rejects_malformed_term_kept_by_builder`, `rejects_share_role_weaker_than_its_relation`, `module_type_without_visibility_rejected`.
- [x] 2.3 Contribute built-ins through `CoreModule` exactly as design D2: `core/household` (virtual relations, 12 permissions), `core/group`, `core/account`, `core/link`; compile the visibility closure (D16) and the list-dependency closure per type (D7); test first: `schema::tests::builtins_compile`, `household_permission_table_matches_roles`, `household_role_relations_are_not_writable`, `visibility_closure_includes_parent_and_viewer`.
- [x] 2.4 Register the `[authz]` section (`audit_retention_days`, default 365, min 1) and wire schema compilation into startup; test first: `stube` `startup::tests::invalid_authz_declaration_fails_startup_naming_module` and `config::tests::authz_retention_zero_fails_startup`.

## 3. Tuple store, RLS and writes

- [x] 3.1 Migrations `0001_tuples` and `0002_audit` (tables, indexes, sequence, revision trigger, `core.enable_tenant_isolation`/`core.enable_instance_scope` calls, `authz_audit_guard`); test first: `store::tests::tuples_invisible_without_household`, `tuple_in_other_household_has_no_effect`, `household_tx_cannot_delete_audit_rows`, `audit_rows_cannot_be_updated`, `instance_insert_requires_system_actor`, plus core-foundation's RLS startup check passing on the new tables.
- [x] 3.2 Implement `write` (validation, upsert setting expiry, delete, audit `tuple.added`/`updated`/`removed` only for real changes, type-revision and `acl_epoch` bumps); test first: `write::tests::write_to_permission_rejected_and_nothing_stored`, `disallowed_subject_type_rejected`, `duplicate_add_stores_one_tuple_and_one_audit_entry`, `expiry_change_audited_as_updated`, `rollback_leaves_no_tuple_and_no_audit`, `foreign_household_tuple_rejected`, `share_bumps_acl_epoch`, `non_visibility_write_keeps_acl_epoch`.
- [x] 3.3 Implement `remove_object` (tuples as object or subject, audit; link revocation hooks in once links exist in group 11); test first: `write::tests::remove_object_deletes_tuples_both_sides` and `remove_object_bumps_acl_epoch`.
- [x] 3.4 Implement `acl_epoch` for modules (R70): returns the epoch of the transaction's household, available through `ctx.authz()` once 7.2 wires the engine; test first: `write::tests::module_reads_acl_epoch_that_rises_after_share` and `acl_epoch_of_other_household_not_readable`.
- [x] 3.5 Fold visibility-tuple expiry into `acl_epoch` (D16): `expiry_watermark` column and `authz_tuples_by_expiry` index in `0001_tuples`; `acl_epoch` bumps the epoch once when a visibility tuple expired after the watermark; test first: `write::tests::expired_visibility_tuple_bumps_epoch_before_prune` (asserts the same increase as deleting the tuple), `expired_non_visibility_tuple_keeps_epoch`, `second_read_after_expiry_does_not_bump_again`.
- [x] 3.6 Retain removed objects' tuples (D11): `core.authz_removed_tuples` in `0001_tuples`, `remove_object` moves tuples there in the same statement; test first: `write::tests::remove_object_retains_tuples_for_check_removed`, `retained_tuples_stay_in_their_household`. (Evaluating them, `check_removed`, needs the engine: task 4.5.)

## 4. Check evaluation

- [x] 4.1 Subject expansion `S(principal)` with nested groups, household usersets, depth 32 and cycle safety; test first: `engine::tests::nested_group_member_is_expanded`, `group_cycle_terminates`, `instance_admin_flag_adds_nothing`, `agent_principal_expands_to_its_account`, `household_less_principal_is_error`.
- [x] 4.2 Object walk: direct (one probe), computed userset, arrow, `Household` term, union, expiry filter, virtual household relations; test first: `engine::tests::editors_can_view`, `inherits_from_parent_chain`, `sibling_grant_does_not_leak`, `household_edit_audience_excludes_guest`, `household_term_grants_admin_without_query`, `expired_tuple_grants_nothing`, `role_change_takes_effect_without_tuples`.
- [x] 4.3 Depth limit and cycle markers with taint propagation, metric `stube_authz_depth_exceeded_total`; test first: `engine::tests::chain_of_40_is_denied_and_counted`, `truncated_walk_does_not_poison_shallower_check`, `cycle_cut_is_not_memoised`.
- [x] 4.4 Fail closed on undeclared type or permission; test first: `engine::tests::undeclared_permission_is_error_not_grant` and `check_on_core_account_grants_nothing`.
- [x] 4.5 `check_removed` (plus `check-removed` in `authz.wit`, an additive `Authz` method) evaluates a permission with removed objects' own tuples (and removed ancestors' through arrows) from `core.authz_removed_tuples` and everything else from the live graph (D11); test first: `engine::tests::removed_viewer_check_removed_true`, `never_shared_member_check_removed_false`, `removed_tuples_ignored_by_check_list_and_explain`, `check_removed_of_other_household_not_readable`.

## 5. Consistency, cache, batch and access

- [x] 5.1 Revision read per top-level call, request memo, memo and `S` cleared on `write`/`remove_object`, dirty transactions bypass the shared cache; test first: `consistency::tests::false_then_grant_then_true_in_same_tx`, `group_add_then_check_in_same_tx`, `uncommitted_write_not_visible_to_other_tx_cache`, `long_tx_sees_revocation_committed_after_it_began`.
- [x] 5.2 Shared moka check cache (never stores tainted results) with expiry-aware TTL; test first: `consistency::tests::committed_revocation_not_served_from_cache`, `cache_entry_expires_with_earliest_tuple_expiry`, `membership_change_invalidates_cache`.
- [x] 5.3 `check_batch` (≤ 1000, shared memo); test first: `engine::tests::batch_equals_individual_checks` and `batch_over_1000_rejected`.
- [x] 5.4 `access()` with visibility permission; test first: `access::tests::invisible_object_is_not_found` and `visible_but_not_editable_is_forbidden`.

## 6. Listing

- [x] 6.1 `list_objects`: `all_objects` detection, reverse walk with wildcard seeds, byte-bounded shared candidate cache, at most 4 MiB of request-local candidate reuse for paginated sets too large for the shared cache, per-page authorization re-verification, and sealed cursors via the gateway helper; test first: `list::tests::paginates_250_albums_in_three_pages_without_duplicates`, `admin_share_listing_is_all_objects`, `empty_page_for_guest_without_shares`, `matches_check_for_every_object` (property test over random graphs, including `Household` terms behind arrows), `unrelated_type_write_keeps_cached_set`, `candidate_set_is_reused_and_revocation_still_denies_next_page`, `consistency::tests::request_candidate_cache_holds_large_sets_within_its_byte_budget`, `foreign_cursor_rejected_400`.
- [x] 6.2 `list_subjects` with groups, household usersets and `Household` terms expanded; test first: `list::tests::group_members_listed_once`, `household_everyone_expands_to_all_members`, `household_manage_term_expands_to_admins`.

## 7. Membership hooks, wiring and performance gate

- [x] 7.1 Migration `0003_memberships_hooks`: revision/epoch trigger and purge-on-delete trigger on `core.memberships`; test first: `hooks::tests::removed_member_loses_direct_tuples` (membership deleted in an `InstanceTx`), `rejoined_member_does_not_regain_shares`, `membership_change_bumps_acl_epoch`.
- [x] 7.2 Build `Arc<dyn Authz>` in the `stube` binary and expose it through `ModuleCtx::authz()`; test first: `stube` `ctx::tests::module_ctx_exposes_authz_that_checks_builtin_types`.
- [ ] 7.3 Reference dataset seeder, `perf::check_p99_depth_20` (ignored test), `make perf-authz` and CI job `authz-perf`; test first: the perf test fails against a stub engine with an artificial 20 ms delay, then passes on the real engine within 10 ms cold / 0.5 ms warm.

## 8. REST: check, explain and audit

- [x] 8.1 `POST /api/v1/authz/check` as a `RouteSpec` (`core:read`), with disabled-module objects treated as not found; test first: `http::tests::self_check_returns_allowed`, `unseen_and_nonexistent_objects_both_false`, `malformed_object_is_400_validation_with_pointer`, `link_principal_is_403`, `household_less_token_is_403_household_required`, `disabled_module_object_is_404`.
- [x] 8.2 Explain mode and `subject` gated by household `manage`, evaluated with the subject's role, no cache; test first: `http::tests::admin_explains_member_denial_with_household_node_false` and `member_explain_is_403_forbidden`.
- [x] 8.3 `GET /api/v1/authz/audit` (`view_audit`, `core:admin`, sealed cursor, `object` filter); test first: `http::tests::admin_reads_audit_newest_first` and `member_reading_audit_is_403`.
- [x] 8.4 OpenAPI fragments for these routes; test first: `openapi::tests::authz_paths_present`.

## 9. REST: groups

- [ ] 9.1 Migration `0004_groups`; `POST`, `GET`, `PATCH`, `DELETE /api/v1/groups…` gated by `manage_groups`/`view`; group deletion removes every tuple naming it; `write` refuses `core/group` objects and subjects absent from the household's `core.groups` (validation); test first: `groups::tests::write_naming_foreign_group_rejected`, `groups::tests::admin_creates_group_201_as_manager`, `member_create_group_403`, `guest_outside_group_gets_404`, `delete_group_removes_all_tuples_naming_it`, `retried_create_rename_delete_with_same_key_replay`.
- [ ] 9.2 `PUT`/`DELETE /api/v1/groups/{id}/members/{member_id}` for accounts and nested groups, household-membership validation; test first: `groups::tests::nest_group_grants_through_parent_group`, `non_member_account_400`, `plain_member_add_403`, `retried_member_add_and_remove_replay`.

## 10. REST: shares

- [x] 10.1 `POST /api/v1/shares` with object resolution via `ObjectResolver`, subject validation, role validation, no-escalation rule, one-role replacement; test first: `shares::tests::share_with_account_grants_edit`, `household_members_audience_excludes_guests`, `nonexistent_object_404_for_admin`, `invisible_object_404`, `non_member_subject_400`, `unknown_role_400`, `viewer_granting_editor_403`, `no_share_permission_403`, `promote_viewer_to_editor_keeps_id_and_audits_both`, `past_expiry_400`, `retried_share_with_same_key_replays`.
- [x] 10.2 `GET /api/v1/shares?object=` and `?subject=me` (sealed cursors, disabled modules omitted) and `DELETE /api/v1/shares/{id}` (share-role, non-link tuples only); test first: `shares::tests::owner_lists_two_shares`, `viewer_listing_shares_403`, `shared_via_group_appears_for_me`, `others_direct_shares_hidden`, `recipient_leaves_share_204`, `unrelated_revoke_404`, `structural_tuple_delete_404`, `retried_revoke_with_same_key_replays_204`.
- [x] 10.3 Regenerate `server/openapi.json` and the Dart client `stube_api` (`make api-client`); no apps exist yet to update; verify `make api-check` passes.
- [x] 10.4 `PATCH /api/v1/shares/{id}` changes a share that exists, never creates one, and needs `If-Match` with the share's `etag`; `DELETE` reads the share under the tuple lock (issue #1588); test first: `shares::update::tests::read_remove_then_change_leaves_no_share`, `a_change_that_waits_for_a_removal_leaves_no_share`, `a_removal_that_waits_for_a_role_change_removes_the_share`, `a_share_changed_since_it_was_read_is_left_alone`, `a_change_needs_what_sharing_needs`, `another_households_share_is_not_found`.
- [x] 10.5 The web share panel changes roles through `PATCH /shares/{id}`, shares again on a server that lists no `etag`, and says when the share was removed or changed meanwhile; test first: `web/packages/ui/test/share-panel.test.ts`.

## 11. Share links: create, list, revoke

- [x] 11.1 Migration `0005_share_links`; `POST /api/v1/share-links` (`ReplaySealed`, fragment URL, SHA-256 at rest, default 7 d, max 365 d); `remove_object` and the membership purge trigger revoke links; test first: `links::tests::create_returns_256_bit_token_fragment_url_and_7_day_expiry`, `create_without_share_permission_403`, `retried_create_with_same_key_returns_same_token`, `deleted_object_link_redeem_404`, `removed_member_links_revoked`.
- [x] 11.2 `GET /api/v1/share-links` (per object with `share`, household-wide with `manage` and `core:admin`) and `DELETE /api/v1/share-links/{id}`; test first: `links::tests::listing_never_contains_token`, `admin_lists_all_household_links`, `member_household_listing_403`, `member_without_rights_revoke_403`, `invisible_object_revoke_404`, `retried_revoke_with_same_key_204`.
- [x] 11.3 The `mine=true` link listing keeps every link whose object no longer resolves for its maker, as it did for upload requests, so that they can end it; test first: `links::tests::only_its_maker_keeps_a_link_whose_object_no_longer_resolves`.

## 12. Share links: redemption

- [x] 12.1 `POST /api/v1/share-links/redeem` (anonymous, Idempotency-Key ignored): atomic attempt reservation in an `InstanceTx`, then `LinkTokenIssuer` (fake in unit tests; the binary wires identity's), scopes from the role, `Link` principal expansion via `Principal.link_id`; test first: `links::tests::redeemed_token_reads_linked_album`, `viewer_link_token_has_read_scope_only`, `editor_link_token_has_write_scope`, `expired_revoked_unknown_all_404`, `link_cannot_reach_sibling_404`, `link_principal_cannot_share_403`, `idempotency_key_ignored_on_redeem`.
- [x] 12.2 Implement core-foundation's `LinkLookup` (R61) over `core.share_links` in an `InstanceTx`, with scopes derived from the role, and hand it to identity's verifier in the binary (the end-to-end 401 test belongs to identity's link-verifier task); test first: `links::tests::lookup_live_link_returns_household_expiry_and_read_scope`, `lookup_revoked_link_reports_revoked`, `lookup_object_removed_link_reports_revoked`, `lookup_expired_link_reports_past_expiry`, `lookup_unknown_link_is_none`.
- [x] 12.3 Argon2id (RFC 9106 §4 second set) behind a 2-permit semaphore with 2 s queue timeout; 401 with `WWW-Authenticate: Stube-Link-Password`; test first: `links::tests::missing_or_wrong_password_401_with_www_authenticate`, `twenty_concurrent_wrong_passwords_verify_at_most_five`, `sixth_attempt_429_with_retry_after`, `queue_overflow_429`.
- [x] 12.4 Opening a link without a password counts no attempt; test first: `links::tests::twenty_at_once_open_a_link_without_a_password`.

## 13. CloudEvents for sharing

Requires: jobs-and-events group 11 ("Event outbox")

- [x] 13.1a Share events only: `dev.stube.core.share.created|updated|deleted` in the sharing service's transaction, declared as event types; proved by `events::tests::share_created_event_commits_with_share`, `denied_share_emits_nothing`, `role_change_emits_share_updated` and `tests/search.rs::a_share_and_its_revocation_reach_the_outbox`.
- [ ] 13.1 Write `dev.stube.core.share.*`, `dev.stube.core.link.*` and `dev.stube.core.group.*` events to the outbox in the service transaction and declare them as `EventType` contributions; test first: `events::tests::share_created_event_commits_with_share`, `denied_share_emits_nothing`, `link_event_never_contains_token`, `role_change_emits_share_updated`, `group_rename_emits_group_updated`.

## 14. Purge subscribers and prune job

Requires: jobs-and-events group 12 ("Sequencer"); jobs-and-events group 13 ("Router and delivery lanes"); jobs-and-events group 6 ("Recurring jobs")

- [ ] 14.1 Subscribers `core.authz-household-purge` (`dev.stube.core.household.deleted`) and `core.authz-module-purge` (`dev.stube.core.module.purged`), each in an `InstanceTx`; bulk deletion is handed to an instance job deduplicated per household, never run in the delivery transaction (R69); test first: `events::tests::purge_subscriber_enqueues_one_job_per_household`, `events::tests::household_deleted_purges_tuples_links_groups_audit`, `module_purged_removes_only_that_modules_tuples`, `purge_is_idempotent_on_redelivery`.

  Done so far: the module half (`core.authz-module-purge`, wired in the `stube` crate), proved in `server/crates/stube/tests/authz_purge.rs` by `purge_subscriber_enqueues_one_job_per_household`, `module_purged_removes_only_that_modules_tuples`, `module_purge_keeps_tuples_written_after_the_purge` and `purge_is_idempotent_on_redelivery`. The household half is open.
- [ ] 14.2 Recurring instance job `core.authz.prune`; test first: `prune::tests::default_retention_keeps_364_drops_366_days`, `prune_removes_long_expired_tuples_only`, `prune_of_expired_visibility_tuple_bumps_acl_epoch`, `prune_drops_removed_tuples_after_30_days`.

## 15. MCP tools

Requires: mcp-host group 5 ("Tool pipeline"); mcp-host group 6 ("Core tools and parity harness"); mcp-host group 9 ("Confirmation of destructive tools"); mcp-host group 10 ("Idempotency over MCP")

- [ ] 15.1 `core_authz_check` (read-only) and `core_list_shares` (read-only) as `ToolSpec`s with `ParityCase`s; test first: `mcp::tests::check_tool_matches_rest`, `list_shares_tool_matches_rest`, `member_agent_explain_returns_forbidden_problem`.
- [ ] 15.2 `core_share`, `core_update_share` (`PATCH /shares/{id}`, with the `etag` as an argument), `core_unshare` as destructive tools requiring confirmation and `idempotency_key`, confirmation text without user-controlled strings; no tool creates share links (REST-only, R43); test first: `mcp::tests::share_tool_denied_returns_forbidden_problem`, `share_waits_for_confirmation`, `share_without_idempotency_key_400`, `retried_share_with_same_key_replays`, `confirmation_names_global_id_not_title`, `exposing_tools_annotated_destructive`, `no_tool_creates_share_link`, `create_share_link_tool_name_is_32602`.
- [x] 15.2a Revoke an existing share link by global ID through the destructive MCP tool, using the host's approval, confirmation and transactional replay. Test first with `revoke_link_parity`, `revoke_link_after_approval_narrows` and `revoke_link_confirmation` in stube/tests/private_folder.rs.
- [x] 15.2b Create one direct Files account grant with `core_share` and preserve existing grants. Test first with `member_creation_parity` and `member_creation_preserves_rest_expiry` in stube/tests/private_folder.rs.
- [x] 15.2c Confirm a role-only change with `core_update_share` for direct Files account grants. Test first with `member_role_parity` in stube/tests/private_folder.rs.

## 16. Verification

- [ ] 16.1 Run `make check` and the project `verify` skill; both pass.

## 17. Link-only share roles

Requires: authorization group 2 ("Schema compiler, built-ins and configuration"); authorization group 10 ("REST: shares")

- [x] 17.1 `AuthzTypeDef::link_share_role` (module contract 1.49): the relation accepts links only, and direct shares and role changes refuse it; test first: `links::tests::link_only_role_is_held_by_links_alone`, `schema::tests::a_link_only_share_role_accepts_links_and_nothing_else`.
