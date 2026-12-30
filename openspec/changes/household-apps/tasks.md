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

## 5. Open household apps in Hub

Requires: household-tables group 6

- [ ] 5.1 Fail `hub_dynamic_apps_clear_on_switch_or_failure` before wiring authorized launcher entries, including late replies, invalid targets and disablement.
- [ ] 5.2 Fail `hub_publish_open_remove_compact_and_wide` and `hub_revocation_clears_published_grid` before connecting owner controls and links to the original grid. Cover read-only and editor roles, accessibility and visual review. Update Hub instructions and run make check-dart-visuals.

## 6. Verify one inventory across clients

- [ ] 6.1 Fail `web_owner_hub_editor_published_inventory` against a disposable server. Publish on web, edit in Hub, confirm the original row on web and through REST and MCP, revoke, remove and republish. Record evidence and device limitations in the owning issue. Run focused server, Flutter and web checks, make spec-check, make check, verify and all applicable required CI checks.
