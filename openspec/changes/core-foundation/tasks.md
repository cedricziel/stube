# Tasks

Each group is one PR (under ~500 changed lines). Within a task, write the named test first and watch it fail. Groups 1 to 16 need nothing outside this change. Groups 17 to 22 wait for the groups named in their `Requires:` lines (cited by number and title); the change is archived when every group has landed.

## 1. Global IDs (`stube-sdk`)

- [x] 1.1 Rename the crate `stube-core` to `stube-sdk` (directory, package name, workspace dependency, `use` paths) and declare `[package.metadata.stube] kind = "sdk"`; prove with `make check` (the architecture check fails while the crate is undeclared)
- [x] 1.2 Add `Id<K>`, `IdKind`, `id_kind!`, `Household`/`HouseholdId`, `Account`/`AccountId`, `Session`/`SessionId` with canonical `Display`; prove with failing test `ids::tests::renders_canonical_lowercase_global_id`
- [x] 1.3 Add strict `FromStr` for `Id<K>` and untyped `GlobalId`; prove with failing tests `ids::tests::rejects_non_canonical_forms` (uppercase, wrong prefix, missing segment, v4 UUID, overlong segment) and `ids::tests::typed_id_rejects_other_module_or_type`
- [x] 1.4 Generate IDs with a process-wide `ContextV7`; prove with failing test `ids::tests::ids_generated_in_a_burst_sort_in_generation_order`
- [x] 1.5 Add serde (string form) and sqlx `Type`/`Encode`/`Decode` (bare `uuid`); prove with failing test `ids::tests::serde_round_trips_the_string_form` (database round trip in 8.3)

## 2. Problem details (`stube-sdk`, `stube`)

- [x] 2.1 Add `Problem`, `CoreProblem` and `IntoResponse` (`application/problem+json`); prove with failing tests `problem::tests::renders_rfc9457_members` and `problem::tests::core_registry_maps_each_slug_to_its_status` (all 16 slugs)
- [x] 2.2 Add `Problem::validation` (`FieldError { pointer, detail }`), `Problem::module`, `Problem::standard`; prove with failing tests `problem::tests::validation_lists_json_pointers`, `problem::tests::module_problem_type_is_namespaced` and `problem::tests::standard_type_uri_is_used_verbatim`
- [x] 2.3 Add `IdPath<K>` and `stube_sdk::http::Json<T>`; prove with failing tests `http::tests::malformed_path_id_is_not_found` and `http::tests::malformed_body_id_points_at_field`
- [x] 2.4 Set `fallback`, `method_not_allowed_fallback`, `CatchPanicLayer` in `stube::app`; prove with failing tests `tests::unknown_path_returns_not_found_problem`, `tests::wrong_method_returns_405_with_allow`, `tests::panic_returns_internal_problem_without_message`

## 3. Configuration (`stube`)

- [x] 3.1 Add the `ConfigSections` registry (paths and subsections, secret keys) and the `[server]` (incl. `data_dir`, `master_key_file`, `trusted_proxies`), `[database]`, `[observability]` sections; figment from defaults, TOML, `STUBE_*`; prove with failing tests `config::tests::env_overrides_file`, `config::tests::nested_env_key`, `config::tests::hyphenated_module_id_from_env`, `config::tests::stube_listen_aliases_server_listen`, `config::tests::canonical_listen_variable_beats_alias`, `config::tests::subsection_registered_by_other_crate_is_accepted`
- [x] 3.2 Resolve the file from `--config`, `STUBE_CONFIG`, `./stube.toml`; prove with failing tests `config::tests::explicit_missing_file_is_an_error` and `config::tests::no_file_uses_defaults_and_env`
- [x] 3.3 Add `Secret<String>` accepting any scalar, `_FILE` resolution for every registered secret key, value-free errors; prove with failing tests `config::tests::secret_from_file_strips_one_newline`, `config::tests::secret_and_file_variant_together_is_an_error`, `config::tests::unreadable_secret_file_names_path`, `config::tests::secret_debug_is_redacted`, `config::tests::numeric_secret_error_omits_value`
- [x] 3.4 Report unknown keys (after all registrations), top-level keys, wrong types and unknown module sections with key and source; prove with failing tests `config::tests::typo_names_key_and_file`, `config::tests::top_level_key_points_to_section`, `config::tests::later_registered_section_is_not_unknown`, `config::tests::unknown_module_section_is_an_error`
- [x] 3.5 Validate and default `server.public_url`; prove with failing tests `config::tests::public_http_url_rejected`, `config::tests::non_loopback_listen_requires_public_url`, `config::tests::loopback_listen_defaults_public_url`
- [x] 3.6 Load config in `main` before binding (`database.url` optional until 11.1); prove with failing integration test `tests/config_startup.rs::invalid_config_exits_nonzero_without_binding`

## 4. Manifest and registry (`stube-sdk`)

- [x] 4.1 Add `MODULE_CONTRACT_VERSION`, the `#[non_exhaustive]` `Manifest` with const builders (`contract`, `requires`, `capabilities`, `protocols`, `default_enabled`, `secret_keys`); prove with failing tests `registry::tests::incompatible_major_is_refused`, `registry::tests::newer_minor_requirement_is_refused`, `registry::tests::compatible_range_is_accepted`
- [x] 4.2 Validate ids (pattern, length, `v[0-9]+`, reserved core ids, duplicates); prove with failing test `registry::tests::rejects_reserved_and_malformed_ids`, `registry::tests::external_module_named_core_is_rejected` (keep `rejects_a_second_module_with_the_same_id`)
- [x] 4.3 Add `Registry::resolve(&ModulesConfig)` with deterministic topological order (core first); prove with failing tests `registry::tests::required_module_starts_first`, `registry::tests::independent_modules_order_by_id`, `registry::tests::missing_or_disabled_requirement_is_an_error`, `registry::tests::cycle_is_reported_with_path`
- [x] 4.4 Add `Capability` (incl. reserved `Notify`, `Mail`, `HttpOutbound`, `Scratch`), `Hosts` and provider checks; prove with failing tests `registry::tests::declared_capability_without_provider_fails`, `registry::tests::unknown_capability_name_fails`
- [x] 4.5 Update `CLAUDE.md` rules: modules depend only on `stube-sdk` plus pure helper crates without service access (R58), first-party modules included; verify by reading the rendered rule
- [x] 4.6 Deny `missing_docs` in `stube-sdk` and add `make semver` (run by `make check` and a CI job) running `cargo semver-checks` for `stube-sdk` against the latest stable release tag, with the allowed change type following `MODULE_CONTRACT_VERSION` (skipped until the first release exists); verify by running the same command against a scratch change that removes a public item and watching it fail

## 5. Contributions registry and core pseudo-module (`stube-sdk`, `stube`)

- [x] 5.1 Add `Contribution`, `Contributions` (type map `add`/`get`), `ContributionValidator`; fail on kinds without a validator; prove with failing tests `contributions::tests::duplicate_keyed_contribution_is_rejected`, `contributions::tests::kind_without_validator_fails_startup`, `contributions::tests::contribution_needing_undeclared_capability_warns`
- [x] 5.2 Add `WellKnownClaim` with its validator; prove with failing tests `contributions::tests::duplicate_well_known_claim_names_both_modules`, `contributions::tests::core_owned_well_known_name_is_refused`, `contributions::tests::claim_target_outside_dav_mount_is_refused`
- [x] 5.3 Add `CoreModule` assembled in `stube` and validated like any module; prove with failing test `tests::core_module_contributions_pass_the_same_validators`
- [x] 5.4 Add `SnapshotSource` (without `page`, which needs `ModuleCtx` and `HouseholdTx` and arrives in 6.3), `SnapshotRecord`, `BackfillDecl` and the backfill validator; prove with failing tests `contributions::tests::backfill_without_snapshot_source_fails`, `contributions::tests::second_snapshot_source_for_prefix_fails`, `contributions::tests::snapshot_record_type_has_snapshot_suffix`

## 6. Principal, TxScope and ModuleCtx (`stube-sdk`)

- [x] 6.1 Add `Role`, `PrincipalKind`, `ClientId`, `Scopes`, `Jti`, `Principal` (with `auth_time`; `#[non_exhaustive]`, `mint` behind `core-mint`) and the traits `TokenVerifier`, `AppPasswordVerifier`, `LinkLookup` with `LinkState` (no implementations); prove with failing tests `principal::tests::link_principal_has_no_account`, `principal::tests::instance_admin_is_scope_based`, `principal::tests::auth_time_round_trips`
- [x] 6.2 Add `TxScope` (`from_principal`; `for_job`/`for_event` behind `core-mint`), `TxSource`, `HouseholdTx`; prove with failing tests `scope::tests::principal_without_household_is_household_required` and the compile-fail test `scope::tests::module_cannot_build_scope_from_household_id` (trybuild)
- [x] 6.3 Add `ModuleCtx`, `ModuleCtxBuilder` (services type map, declared capabilities), `ModuleMetrics`, and `SnapshotSource::page` with `SnapshotPage`; prove with failing tests `ctx::tests::module_reads_only_its_section_without_enabled`, `ctx::tests::undeclared_capability_accessor_errors`, `ctx::tests::builder_fails_when_a_required_service_is_missing`
- [x] 6.4 Extend `scripts/check-architecture.py` to fail when a `kind = "module"` crate enables `stube-sdk/core-mint`; prove with failing test `scripts/tests/test_check_architecture.py::test_module_enabling_core_mint_fails`

## 7. `stube-db`: pool and migration runner

- [x] 7.1 Create `stube-db` with `Db::connect_lazy` (timeouts, `after_release` hygiene) and `testing::TestDb` (the admin URL in `STUBE_TEST_DATABASE_URL` when set, else a `pgvector/pgvector:pg16` container started with the `docker` CLI; fresh database, non-superuser role, `TEMP` revoked; the integration tests enable `testing` through a self dev-dependency; CI runs a Postgres service); prove with failing test `tests/pool.rs::test_db_connects_as_non_superuser_without_temp`
- [x] 7.2 Bootstrap and per-source migrations with checksums under an advisory lock; prove with failing tests `tests/migrate.rs::fresh_database_applies_all_and_records_them`, `tests/migrate.rs::restart_executes_nothing`, `tests/migrate.rs::failing_migration_is_rolled_back_and_unrecorded`
- [x] 7.3 Refuse checksum mismatches, unknown recorded versions, version gaps; prove with failing tests `tests/migrate.rs::edited_migration_aborts`, `tests/migrate.rs::database_newer_than_binary_aborts`, `migrate::tests::gap_in_versions_is_rejected`
- [x] 7.4 Add the schema-only lexer; prove with failing tests `migrate::tests::top_level_update_is_rejected`, `migrate::tests::dml_in_dollar_quoted_body_is_allowed`, `migrate::tests::dml_keyword_in_string_or_comment_is_allowed`, `migrate::tests::top_level_do_block_is_rejected`, `migrate::tests::data_modifying_cte_is_rejected`, `migrate::tests::dollar_quote_outside_function_is_rejected`, `migrate::tests::foreign_schema_reference_is_rejected`, `migrate::tests::core_helper_call_is_allowed`, `migrate::tests::policy_and_rls_statements_are_rejected`
- [x] 7.5 Serialize concurrent runners; prove with failing test `tests/migrate.rs::two_runners_apply_each_migration_once`
- [x] 7.6 Extend the lexer so migration code cannot change the household binding (`set_config`, `SET`/`RESET`, function `SET` clauses, `ALTER ROLE|DATABASE … SET`, `SECURITY DEFINER`, PL/pgSQL `EXECUTE`, `query_to_xml` family, `dblink*`, languages other than `sql`/`plpgsql`); prove with failing tests `migrate::tests::set_config_in_function_body_is_rejected`, `migrate::tests::function_set_clause_is_rejected`, `migrate::tests::plpgsql_execute_is_rejected`, `migrate::tests::query_to_xml_is_rejected`, `migrate::tests::security_definer_is_rejected`, `migrate::tests::trigger_function_without_settings_is_allowed`; the integration test `tests/rls.rs::migration_function_cannot_switch_household` moved to 8.2, which adds the household transactions it needs
- [x] 7.7 Replace the `docker` CLI in `testing::TestDb` with `testcontainers` (same image and tag, one container per test, published on loopback, data on `tmpfs`, 120 s startup timeout; CI runs `stube-db` tests without `STUBE_TEST_DATABASE_URL`); prove with failing tests `tests/testing.rs::container_listens_on_loopback_and_is_removed_on_drop`, `scripts/tests/test_container_harness_ci.py::test_the_rust_job_runs_stube_db_tests_without_the_server_override`

## 8. `stube-db`: tenancy and transactions

- [x] 8.1 Add `core/db` migration 1 (helper functions, `households` with `deleted_at` and policies), `InstanceTx`, `Households::create/get/list_active/soft_delete`; prove with failing tests `tests/households.rs::creates_household_with_v7_id`, `tests/households.rs::rejects_blank_name`, `tests/households.rs::soft_delete_keeps_record_and_hides_from_active`, `tests/households.rs::soft_delete_twice_keeps_first_time`, `tests/rls.rs::instance_tx_lists_all_households`, `tests/rls.rs::plain_session_sees_no_households`
- [x] 8.2 Add `household_tx` from `TxScope` (both settings, `search_path` ending in `pg_temp`) implementing `TxSource`; prove with failing tests `tests/rls.rs::reads_only_own_household`, `tests/rls.rs::setting_changed_in_transaction_rolls_back_at_commit`, `tests/rls.rs::insert_for_other_household_is_denied`, `tests/rls.rs::delete_of_other_household_row_affects_nothing`, `tests/rls.rs::household_tx_sees_only_own_household_record`, `tests/rls.rs::household_tx_cannot_update_households`, `tests/rls.rs::instance_tx_sees_no_tenant_rows`, `tests/rls.rs::module_tx_resolves_own_schema_first`, `tests/rls.rs::deleted_household_still_accepts_household_tx`, `tests/rls.rs::migration_function_cannot_switch_household` (from 7.6: a migration that tries it never applies, and the household seen by the next query is still the bound one)
- [x] 8.3 Connection hygiene; prove with failing tests `tests/rls.rs::setting_does_not_survive_connection_reuse`, `tests/rls.rs::session_level_scope_does_not_leak_to_next_household`, `tests/rls.rs::temp_table_creation_is_denied`, `tests/rls.rs::household_id_round_trips_through_uuid_column`

## 9. `stube-db`: startup invariants

- [x] 9.1 Role checks (superuser, `BYPASSRLS`, inherited via `pg_has_role`, `TEMP` privilege); prove with failing tests `tests/invariants.rs::superuser_role_is_refused`, `tests/invariants.rs::inherited_superuser_membership_is_refused`, `tests/invariants.rs::temp_privilege_is_refused`
- [x] 9.2 Relation placement and kinds; prove with failing tests `tests/invariants.rs::table_in_public_is_named`, `tests/invariants.rs::materialized_view_is_named`, `tests/invariants.rs::extension_objects_are_ignored`
- [x] 9.3 Policy shape via `pg_policies` against helper-created reference policies; prove with failing tests `tests/invariants.rs::table_without_policy_is_named`, `tests/invariants.rs::extra_permissive_policy_is_named`, `tests/invariants.rs::altered_helper_expression_is_named`, `tests/invariants.rs::module_table_without_household_id_is_named`, `tests/invariants.rs::core_table_without_forced_rls_is_named`, `tests/invariants.rs::nullable_household_id_allowed_only_for_jobs_tables`
- [x] 9.4 Verify the `core.*` helper definitions (single, not `SECURITY DEFINER`, digest of catalog fields recorded by `core/db` migration 1); prove with failing tests `tests/invariants.rs::replaced_helper_body_is_named`, `tests/invariants.rs::helper_overload_is_named`

## 10. Sealing (`stube-sdk`, `stube-db`)

- [x] 10.1 Add the `Sealer` trait and `PgSealer` (key file parsing, XChaCha20-Poly1305, AAD, key versions, HKDF `derive` returning `DerivedKey` with `seal`/`open`/`mac`/`verify_mac`); prove with failing tests `sealer::tests::round_trip`, `sealer::tests::purpose_mismatch_fails`, `sealer::tests::tampered_byte_fails`, `sealer::tests::old_version_opens_new_version_seals`, `sealer::tests::removed_version_fails_naming_it`, `sealer::tests::derive_is_stable_and_context_bound`, `sealer::tests::derived_key_from_other_context_cannot_open`, `sealer::tests::derived_mac_verifies_only_same_data_and_purpose`, `sealer::tests::derived_key_opens_value_sealed_before_rotation`, `sealer::tests::derived_mac_from_old_version_verifies_after_rotation`, `sealer::tests::derived_key_fails_naming_retired_version`
- [x] 10.2 Add `core.sealing_keys` (migration `core/db` 2) and the startup key check (first-run creation with mode 0600, missing file, wrong key, loose permissions); prove with failing tests `tests/master_key.rs::first_start_creates_owner_only_key_file`, `tests/master_key.rs::missing_key_after_use_refuses_start`, `tests/master_key.rs::foreign_key_refuses_start_without_printing_keys`, `tests/master_key.rs::world_readable_key_file_refuses_start`, `tests/master_key.rs::start_succeeds_after_retiring_old_version`

## 11. Server startup and readiness (`stube`)

- [x] 11.1 Make `database.url` required; implement the startup sequence (bind, wait for DB, role and `TEMP` checks, migrate, invariants, master key, start, Ready) and the readiness gate; prove with failing tests `tests/startup.rs::routes_return_not_ready_with_retry_after_during_startup`, `tests/startup.rs::missing_database_url_names_the_env_var`, `tests/startup.rs::refused_connection_error_hides_password`
- [x] 11.2 Add `/readyz` with cached DB probe and `checks`; prove with failing tests `tests/readyz.rs::ready_after_startup`, `tests/readyz.rs::not_ready_while_migrating`, `tests/readyz.rs::not_ready_when_database_stops` (after the 1 s probe cache expires), `tests::healthz_ok_while_database_down`
- [x] 11.3 Update `.claude/skills/verify/SKILL.md` to start a throwaway Postgres container with a non-superuser role and `TEMP` revoked, a temporary data dir, and check `/readyz`; update `CLAUDE.md` run instructions; verify by running the skill script end to end

## 12. Module lifecycle in the server (`stube`)

- [x] 12.1 Run `validate_config` for every enabled module and resolve module secret keys before binding; prove with failing tests `tests/lifecycle.rs::unknown_module_key_fails_before_bind`, `tests/lifecycle.rs::module_secret_read_from_file`
- [x] 12.2 Migrate `core/*` then `m_<module>` in startup order and start modules in order; skip instance-disabled modules; prove with failing tests `tests/lifecycle.rs::required_module_migrated_and_started_first`, `tests/lifecycle.rs::disabled_module_contributes_nothing`, `tests/lifecycle.rs::disabled_module_data_survives_reenable`
- [x] 12.3 Stop started modules in reverse on start failure and exit non-zero; prove with failing test `tests/lifecycle.rs::start_failure_stops_started_modules_in_reverse`
- [x] 12.4 Graceful shutdown with `server.shutdown_timeout`; prove with failing tests `tests/lifecycle.rs::in_flight_request_completes_on_sigterm`, `tests/lifecycle.rs::shutdown_timeout_aborts_and_stops_modules`

## 13. Discovery (`stube`, `clients/packages/stube_core`)

- [x] 13.1 Extend `/.well-known/stube` with `public_url`, module `api` and `protocols`, `links`, `Cache-Control`; update `discovery_document_lists_enabled_modules`; prove with failing tests `tests::discovery_includes_public_url_and_links`, `tests::discovery_lists_module_protocols`, `tests::discovery_omits_disabled_modules`, `tests::discovery_is_cacheable_and_identical_for_all_callers`
- [x] 13.2 Extend Dart `ServerInfo` (`publicUrl`, `links`, `ModuleInfo.apiBase`, `ModuleInfo.protocols`); prove with failing tests in `test/server_info_test.dart`: `ignores unknown members`, `parses a document from an older server`
- [x] 13.3 Extend the verify skill to assert `public_url`, `links` and module `api`; verify by running it

## 14. Logs and traces (`stube`)

- [x] 14.1 Install the subscriber (text/JSON, `RUST_LOG` over `observability.log_filter`) and the always-on tracer provider; prove with failing test `telemetry::tests::json_log_line_has_trace_id`
- [x] 14.2 W3C trace context and request spans with route template only; prove with failing tests `tests/tracing.rs::continues_incoming_traceparent`, `tests/tracing.rs::generates_trace_id_without_traceparent`, `tests/tracing.rs::never_records_authorization_cookie_or_query`
- [x] 14.3 `trace_id` in `internal` problems, and the `Redactor` scrubbing secret values and URL credentials from panic and error logs; prove with failing tests `tests/tracing.rs::internal_problem_trace_id_matches_log`, `tests/tracing.rs::panic_log_redacts_secrets_and_keeps_trace_id`, `telemetry::tests::redactor_strips_url_userinfo`
- [x] 14.4 OTLP exporter only when configured; prove with failing tests `telemetry::tests::no_exporter_without_endpoint`, `tests/tracing.rs::exports_spans_to_configured_collector`

## 15. Metrics and admin listener (`stube`)

- [x] 15.1 Admin listener (`/metrics`, `/healthz`, `/readyz`) and `stube_build_info`; prove with failing tests `tests/admin.rs::metrics_served_on_admin_listener`, `tests/admin.rs::metrics_not_on_public_listener`, `tests/admin.rs::metrics_answer_during_startup`, `tests/admin.rs::admin_disabled_binds_no_port`
- [x] 15.2 HTTP duration by method, route template, status; pool gauges; prove with failing tests `tests/admin.rs::metrics_use_route_template_without_ids`, `tests/admin.rs::unmatched_route_label`
- [x] 15.3 `ModuleMetrics` prefix; prove with failing test `tests/admin.rs::module_counter_is_prefixed`, `tests/admin.rs::colliding_exposed_names_fail_startup`
- [x] 15.4 Extend the verify skill to scrape `/metrics`; verify by running it

## 16. Household modules: storage and service (`stube-sdk`, `stube-db`)

- [x] 16.1 Migration `core/db` 3 (`core.household_modules`; 2 is `core.sealing_keys`, 10.2), `HouseholdModules` trait and `HouseholdModulesStore` with 5 s cache and in-process invalidation; prove with failing tests `tests/household_modules.rs::default_enabled_applies_without_choice`, `tests/household_modules.rs::household_choice_overrides_default`, `tests/household_modules.rs::instance_disabled_is_off_everywhere`, `tests/household_modules.rs::instance_scope_can_read_choices`
- [x] 16.2 Add `ClientSurface` with its validator; prove with failing test `contributions::tests::invalid_route_pattern_or_mime_is_refused`

## 17. Household modules: REST and MCP (`stube`)

Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)"); api-gateway group 7 ("stube-gateway: household binding and module enablement (scope `server`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); authorization group 7 ("Membership hooks, wiring and performance gate"); jobs-and-events group 11 ("Event outbox"); mcp-host group 6 ("Core tools and parity harness")

- [x] 17.1 `GET /api/v1/household/modules` with role-dependent visibility and surfaces; prove with failing tests `tests/household_modules_api.rs::member_sees_enabled_only`, `tests/household_modules_api.rs::admin_sees_disabled_without_surface`, `tests/household_modules_api.rs::link_principal_is_forbidden`
- [x] 17.2 `PUT /api/v1/household/modules/{id}`; prove with failing tests `tests/household_modules_api.rs::admin_turns_module_off_and_emits_disabled_once`, `tests/household_modules_api.rs::unchanged_value_emits_no_event`, `tests/household_modules_api.rs::member_is_forbidden`, `tests/household_modules_api.rs::unknown_module_is_not_found`, `tests/household_modules_api.rs::idempotent_retry_replays`
- [ ] 17.3 MCP `core_list_modules` with a parity case; prove with failing test `tests/parity.rs::core_list_modules_matches_rest`

## 18. Module data purge (`stube`)

Requires: jobs-and-events group 3 ("Enqueue, dedup and fairness"); jobs-and-events group 4 ("Claim, leases and fencing"); jobs-and-events group 11 ("Event outbox"); core-foundation group 17 ("Household modules: REST and MCP (`stube`)")

- [x] 18.1 Add `PurgeHook` and the default reverse-FK purge; prove with failing tests `tests/purge.rs::default_purge_removes_only_that_households_rows`, `tests/purge.rs::purge_deletes_module_settings_of_the_household`, `tests/purge.rs::custom_hook_is_called_instead_of_default`
- [x] 18.2 `DELETE /api/v1/household/modules/{id}/data`, job `core.module-purge`, event `dev.stube.core.module.purged`; prove with failing tests `tests/purge.rs::owner_purge_returns_202_and_emits_event_once`, `tests/purge.rs::purge_while_enabled_is_conflict`, `tests/purge.rs::admin_purge_is_forbidden`, `tests/purge.rs::idempotent_retry_returns_same_job`
- [x] 18.3 Serialize purge and enabling on the `core.household_modules` row; refuse turning a module on while its purge is pending; re-check under the lock in the job; prove with failing tests `tests/purge.rs::enable_while_purge_pending_is_conflict`, `tests/purge.rs::member_enable_while_purge_pending_is_forbidden`, `tests/purge.rs::job_skips_module_the_household_turned_on_before_it_runs`, `tests/purge.rs::enable_after_finished_purge_succeeds`, `tests/purge.rs::concurrent_enable_and_purge_never_delete_new_rows`
- [x] 18.4 Refuse, at commit, a module's request transaction whose household turned the module off; prove with failing tests `stube-db/tests/module_write_gate.rs` (admitted-before, running purge, waiting toggle, isolation), `stube/tests/module_write_gate.rs::an_instance_with_a_stale_view_cannot_write_and_the_refusal_is_not_replayed`, and against the real purge job `tests/purge.rs::a_write_admitted_before_the_disable_does_not_survive_a_finished_purge`, `tests/purge.rs::a_write_committing_while_the_purge_runs_is_refused`, `tests/purge.rs::a_second_server_with_a_stale_view_cannot_write_after_the_purge`

## 19. Object resolution (`stube-sdk`, `stube`)

Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)"); api-gateway group 7 ("stube-gateway: household binding and module enablement (scope `server`)"); authorization group 5 ("Consistency, cache, batch and access"); mcp-host group 6 ("Core tools and parity harness")

- [x] 19.1 Add `ObjectResolver`, `ObjectSummary` (its `icon` documented as a name in `stube_sdk::icons::NAMES`, client-architecture amendment C4) and the one-resolver-per-type validator; prove with failing test `contributions::tests::second_resolver_for_a_type_is_refused`
- [x] 19.2 `POST /api/v1/objects/resolve` (grouping, enablement filter, `check_batch`, order, `not_found`); prove with failing tests `tests/resolve.rs::mixed_modules_in_request_order`, `tests/resolve.rs::invisible_and_missing_are_indistinguishable`, `tests/resolve.rs::disabled_module_ids_are_not_found`, `tests/resolve.rs::too_many_or_malformed_ids_point_at_field`
- [ ] 19.3 MCP `core_resolve` with a parity case; prove with failing tests `tests/parity.rs::core_resolve_matches_rest`, `tests/parity.rs::core_resolve_hides_invisible_ids`

## 20. Settings (`stube-sdk`, `stube-db`, `stube`)

Requires: api-gateway group 1 ("stube-sdk: extractors and route contracts (scope `core`)"); api-gateway group 7 ("stube-gateway: household binding and module enablement (scope `server`)"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); authorization group 7 ("Membership hooks, wiring and performance gate"); mcp-host group 6 ("Core tools and parity harness"); mcp-host group 10 ("Idempotency over MCP"); core-foundation group 16 ("Household modules: storage and service (`stube-sdk`, `stube-db`)")

- [x] 20.1 `SettingsSchema` contribution (compile, validate defaults), migration `core/db` 4 (`core.settings`), `SettingsStore`, `ctx.settings(&scope)`; prove with failing tests `contributions::tests::invalid_settings_default_fails_startup`, `tests/settings.rs::defaults_fill_missing_keys`, `tests/settings.rs::invalid_stored_value_falls_back_to_default`
- [x] 20.2 `GET` and `PATCH` endpoints with merge patch and schema validation; prove with failing tests `tests/settings_api.rs::member_patches_own_account_settings`, `tests/settings_api.rs::member_cannot_patch_household_settings`, `tests/settings_api.rs::invalid_value_points_at_key`, `tests/settings_api.rs::disabled_module_settings_not_found` (GET and PATCH), `tests/settings_api.rs::patch_for_disabled_module_stores_nothing`, `tests/settings_api.rs::link_principal_is_forbidden`, `tests/settings_api.rs::idempotent_retry_replays`
- [x] 20.3 MCP `core_get_settings`, `core_update_settings` with parity cases, the module's own scope and a question before each change; prove with failing tests `tests/parity.rs::core_get_settings_matches_rest`, `tests/parity.rs::core_update_settings_matches_rest`, `::a_member_changes_no_household_settings`, `::settings_need_access_to_their_app`, `::settings_change_only_after_the_person_agreed`, `::settings_change_only_as_the_question_shows_them`, `::settings_follow_the_approval_and_not_an_older_token`, `::a_settings_change_needs_a_key_before_anybody_is_asked`, `::a_repeated_settings_change_applies_once`, `::settings_of_an_app_that_is_off_are_not_found`

## 21. Exports (`stube-sdk`, `stube-db`, `stube`)

Requires: authorization group 1 ("Contracts in stube-sdk"); jobs-and-events group 3 ("Enqueue, dedup and fairness"); jobs-and-events group 6 ("Recurring jobs"); blob-storage group 4 ("Staging, atomic reservation and commit"); blob-storage group 6 ("Blob read endpoint and trait read"); api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)")

- [x] 21.1 Add `Exporter`, `Importer`, `ExportSink`, `ExportFormat`; migration `core/db` 5 (`core.exports`); `core/export` authz type from `CoreModule`; prove with failing test `tests/exports.rs::export_object_is_viewable_by_requester_only`
- [x] 21.2 `POST /api/v1/exports` and job `core.export` building the ZIP through `Blobs::put`; prove with failing tests `tests/exports.rs::owner_household_export_contains_manifest_and_module_folders`, `tests/exports.rs::module_without_exporter_is_listed_not_exported`, `tests/exports.rs::instance_disabled_module_is_listed_not_exported`, `tests/exports.rs::non_owner_household_export_is_forbidden`, `tests/exports.rs::account_export_contains_only_own_data`, `tests/exports.rs::idempotent_retry_returns_same_export`
- [x] 21.3 `GET /api/v1/exports/{id}` and the daily expiry job; prove with failing tests `tests/exports.rs::requester_gets_download_link`, `tests/exports.rs::other_member_gets_not_found`, `tests/exports.rs::expired_export_is_gone` (at request time, before the job runs), `tests/exports.rs::cleanup_releases_archive_blob`

## 22. OpenAPI and Dart client

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"); api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [ ] 22.1 Regenerate the Dart API client for the core endpoints of groups 17 to 21 and update `stube_core` callers; verify with the api-gateway drift check and `dart test` in `clients/packages/stube_core`

## 23. Integration check

- [ ] 23.1 Run `make check` and the project `verify` skill; both pass
