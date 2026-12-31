# Tasks

One PR per group, in order. Write the named failing tests first. Run focused checks, verify and required CI on each PR. For every OpenAPI change run make api-client, update affected clients and run make api-check.

## 1. Discover providers without leaking names

- [x] 1.1 Fail `dynamic_apps_are_opt_in_and_never_inherited` before extending ClientSurface and the UI manifest to let both launchers find providers privately. Check legacy serialization, contract versions and generated clients. Update stube-module and stube-core-extension guidance.

## 2. Store one publication per table

Requires: household-tables group 1

- [x] 2.1 Fail `apps_isolate_households_and_racing_publications` before adding the schema-only migration, forced RLS and atomic publication storage needed to keep private links stable.
- [x] 2.2 Fail `hidden_table_is_missing_before_owner_check` and `unpublish_preserves_grants_and_invalidates_link` before binding the service to Records, validating names and icons and advancing visibility on publish and removal.

## 3. Publish and open through REST and MCP

Requires: household-tables group 3

- [x] 3.1 Fail `publish_list_get_remove_parity` and `disabled_or_unreadable_app_is_missing` before wiring the four route and tool pairs, scopes and discovery declaration. Fail `missing_app_scope_forbids_route_and_hides_tool` and cover owner, editor, reader, absent and revoked grants and foreign households.
- [x] 3.2 Fail `publication_retry_reauthorizes_and_preserves_replacement` and `publication_conflict_and_validation_parity` before completing safe replay and problem responses. Regenerate clients, update affected apps and add verify coverage.

## 4. Open authenticated published links on web

Requires: household-tables group 5; household-apps group 3

- [x] 4.1 Fail `web_reader_cannot_manage_or_edit` and `web_app_link_validates_table_id_before_fetching_grid` before registering `/tables/app/{id}` and resolving authenticated links through the app detail route into the existing `/table/<local UUID>` grid. Check editor and reader roles, revoked links, invalid IDs, resync on visibility and focus, compact and wide layouts. Update web instructions and stube-ui guidance.

## 7. Discover household apps in web launchers

Requires: household-apps group 1; household-apps group 4

- [x] 7.1 Fail `web_dynamic_apps_clear_on_switch_or_failure` and `a_household_app_opens_and_reuses_the_tables_window` before discovering authorized session entries in the web launcher and Home, opening them through the declaring bundle. Check late replies, invalid targets, static navigation, disablement and session changes. Update web instructions and stube-ui guidance.

## 8. Manage household apps from the web table

Requires: household-apps group 4; household-apps group 7

- [x] 8.1 Fail `web_publish_launch_and_remove_inventory`, `web_owner_lookup_failure_is_unknown_and_retryable` and `web_publication_changes_use_narrow_invalidation` before adding owner publish and confirmed removal controls beside Share, retryable owner lookup and launcher refresh events. Check keyboard access, labels, compact and wide layouts, reader and editor roles, revoked links and resync. Update web instructions and stube-ui guidance.

## 5. Open authenticated published links in Hub

Requires: household-tables group 6; household-apps group 3

- [x] 5.1 Fail `hub_published_link_rechecks_grants_and_refresh` and `hub_published_link_rejects_malformed_target` before resolving `/app/<global app ID>` through Tables into the original native grid, validating the global app and local table IDs, rechecking on visibility and resume, and clearing rows, drafts and dialogs on denial or removal. Check owner, editor and reader grants, revoked links, direct table links and retry. Update Hub instructions and stube-module and stube-ui guidance.

## 9. Discover household apps in Hub launchers

Requires: household-apps group 1; household-apps group 5

- [x] 9.1 Fail `hub_dynamic_apps_clear_on_switch_or_failure`, `hub_dynamic_app_open_fails_closed_without_a_mount`, `hub_invalid_dynamic_targets_are_ignored`, `hub_dynamic_app_names_count_unicode_scalars`, `hub_static_module_launch_still_opens_the_browser`, `hub_opt_out_provider_is_not_fetched` and `hub_disabled_provider_is_not_fetched` before wiring session-only launcher entries, validated targets and fail-closed opening without external fallback. Check late replies, static navigation and session changes. Update Hub instructions and stube-ui guidance.

## 10. Manage household apps from the Hub table

Requires: household-apps group 5; household-apps group 9

- [x] 10.1 Fail `hub_publish_open_remove_compact_and_wide` and `hub_revocation_clears_published_grid` before adding owner publish and confirmed removal controls beside Share, retryable publication lookup, real native controls with English and German texts, and compact and wide evidence. Check editor and reader roles, revoked and removed links, keyboard labels and accessible tap targets. Update Hub instructions and run `make check-dart-visuals`.

## 6. Verify one inventory across clients

- [x] 6.1 Fail `web_owner_hub_editor_published_inventory` against a disposable server. Publish on web, edit in Hub, confirm the original row on web and through REST and MCP, revoke, remove and republish. Record evidence and device limitations in the owning issue. Run focused server, Flutter and web checks, make spec-check, make check, verify and all applicable required CI checks.

### Evidence for 6.1

- `web_owner_hub_editor_published_inventory` passed in 51s at `4fdc75540` against a fresh server and web build at `cacd4a2d5`. Only the live Flutter test changed from `cacd4a2d5` to `4fdc75540`. The run used the checked-in shared two-person harness from #3005 at `09982641c` and #3012 at `921d1f507`. It proved synthetic owner web publish, editor Hub row save, owner web readback, REST and MCP readback, revocation returning 404 and clearing the open Hub grid and launcher, owner web unpublish and republish with a new app ID and the original row preserved. A positive control Supply Closet published after revocation appeared as a refreshed Hub app tile and matched the REST and MCP listings. The revoked original stayed absent.
- Both destructive MCP unpublish calls required confirmation before denial. The editor attempt returned 403 forbidden and the post-revocation attempt returned 404 not found. Additional denial coverage comes from `web_reader_cannot_manage_or_edit`, `hub_published_link_rechecks_grants_and_refresh`, `missing_app_scope_forbids_route_and_hides_tool`, `disabled_or_unreadable_app_is_missing` and `same_owner_cannot_open_another_households_publication` for role, grant, scope and cross-household denials.
- Additional retry coverage comes from `publication_retry_reauthorizes_and_preserves_replacement` for idempotent replay across replacement and `web_owner_lookup_failure_is_unknown_and_retryable` for retrying a failed owner lookup.
- Focused verification and disposable verify passed, not a blanket `make check`. Apps `4fdc75540`: latency 145 passed, 7 ignored, API freshness and lint passed. Tables `09982641c` used the same Rust inputs (server tree `2f881ac25d1480999d47c671d78f29180dd0b4a2`): server 1264 passed after retries, media 2392, rest 2734. Client and Files cleanup failures passed focused retries except 3 Photos native handoff timeouts that failed on both local revisions and passed independently on another machine at `09982641c` with original limits. `make spec-check` passed 140 + 13 after merging main. Required CI checks remain pending before merge on [#3201](https://github.com/cedricziel/stube/pull/3201). Evidence is posted in [#2993](https://github.com/cedricziel/stube/issues/2993); physical-device and real-input checks remain open there.
