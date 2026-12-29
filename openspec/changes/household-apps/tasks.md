# Tasks

One PR per group, in order. Write the named failing tests first. Run focused checks, verify and required CI on each PR. For every OpenAPI change run make api-client, update affected clients and run make api-check.

## 1. Discover providers without leaking names

- [x] 1.1 Fail `dynamic_apps_are_opt_in_and_never_inherited` before extending ClientSurface and the UI manifest to let both launchers find providers privately. Check legacy serialization, contract versions and generated clients. Update stube-module and stube-core-extension guidance.

## 2. Store one publication per table

Requires: household-tables group 1

- [ ] 2.1 Fail `apps_isolate_households_and_racing_publications` before adding the schema-only migration, forced RLS and atomic publication storage needed to keep private links stable.
- [ ] 2.2 Fail `hidden_table_is_missing_before_owner_check` and `unpublish_preserves_grants_and_invalidates_link` before binding the service to Records, validating names and icons and advancing visibility on publish and removal.

## 3. Publish and open through REST and MCP

Requires: household-tables group 3

- [ ] 3.1 Fail `publish_list_get_remove_parity` and `disabled_or_unreadable_app_is_missing` before wiring the four route and tool pairs, scopes and discovery declaration. Fail `missing_app_scope_forbids_route_and_hides_tool` and cover owner, editor, reader, absent and revoked grants and foreign households.
- [ ] 3.2 Fail `publication_retry_reauthorizes_and_preserves_replacement` and `publication_conflict_and_validation_parity` before completing safe replay and problem responses. Regenerate clients, update affected apps and add verify coverage.

## 4. Open household apps on web

Requires: household-tables group 5

- [ ] 4.1 Fail `web_dynamic_apps_clear_on_switch_or_failure` before discovering session entries in the launcher. Check late replies, invalid targets, static navigation and disablement.
- [ ] 4.2 Fail `web_publish_launch_and_remove_inventory` and `web_reader_cannot_manage_or_edit` before adding owner controls and resolving links into the existing grid. Check keyboard access, labels, compact and wide layouts, revoked links and resync. Update web instructions and stube-ui guidance.

## 5. Open household apps in Hub

Requires: household-tables group 6

- [ ] 5.1 Fail `hub_dynamic_apps_clear_on_switch_or_failure` before wiring authorized launcher entries, including late replies, invalid targets and disablement.
- [ ] 5.2 Fail `hub_publish_open_remove_compact_and_wide` and `hub_revocation_clears_published_grid` before connecting owner controls and links to the original grid. Cover read-only and editor roles, accessibility and visual review. Update Hub instructions and run make check-dart-visuals.

## 6. Verify one inventory across clients

- [ ] 6.1 Fail `web_owner_hub_editor_published_inventory` against a disposable server. Publish on web, edit in Hub, confirm the original row on web and through REST and MCP, revoke, remove and republish. Record evidence and device limitations in the owning issue. Run focused server, Flutter and web checks, make spec-check, make check, verify and all applicable required CI checks.
