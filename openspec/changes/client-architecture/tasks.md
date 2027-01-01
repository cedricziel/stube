# Tasks

Each group is one PR (< ~500 changed lines) and lands its own tests and docs. Every task names the failing test to write first. Rust tests use the Postgres harness from `stube-db`; web unit tests use Vitest (browser mode with Playwright for DOM, shadow-root and drag-and-drop behaviour); end-to-end tests use the Playwright harness of group 18. Commit scopes: `ui` (shell, system apps, components, tokens), `sdk` (`@stube/sdk`, Vite plugin, generated clients, `stube_tokens`), `server` and `core` (Rust), `ci`. Dependencies are `Requires:` lines; a group that another MVP change is still adding is cited as `TODO-REQUIRES: <change> ("<title>")` until its number is known.

## 1. Web workspace and toolchain

- [x] 1.1 Add `pnpm-workspace.yaml` (packages `web/*`, `web/packages/*`, `web/tools/*`, `server/crates/*/web`; `catalog:` with exact `svelte`, `vite`, `typescript`, `@sveltejs/vite-plugin-svelte`), root `package.json` (`packageManager`, `engines.node`), `.nvmrc`, strict `tsconfig.base.json`, ESLint (TypeScript and Svelte strict rules, plus a rule banning literal colours in shell and `@stube/ui` styles, a rule allowing `--glow*` custom properties only in the files D20 lists, and `eslint-comments/require-description` so every suppression states its reason) and Prettier; prove with failing test `web/packages/sdk/test/version.test.ts::exports_contract_version` `web/tools/lint/test/no-literal-colour.test.ts::flags_hex_colour_in_style` and `web/tools/lint/test/glow-allow-list.test.ts::flags_glow_outside_allow_list`.
- [x] 1.2 Add `make web`, `make web-check` (frozen install, Prettier, ESLint, `svelte-check`, `tsc --noEmit`, Vitest) and add `web-check` to `make check`; add the CI `web` job with actions pinned to full commit SHAs; verify `make web-check` fails on a deliberately unformatted file and passes after `make fmt`.

## 2. Design tokens: source and generator

- [x] 2.1 Build the importer `web/tools/tokens/src/import.ts` and `make tokens-import`: read `docs/design/tokens.json` (DTCG 2025.10, from the `design/mvp` handoff) and write `design/tokens/base.tokens.json`, `semantic.light.tokens.json` (Day `$value`) and `semantic.dark.tokens.json` (`$extensions["dev.stube.modes"].dark`) with names, types, descriptions and object forms unchanged; commit the imported files; prove with failing tests `web/tools/tokens/test/import.test.ts::day_value_goes_to_light`, `evening_value_goes_to_dark`, `token_without_dark_value_goes_to_base`, `focus_ring_aliases_stay_aliases`, `translucent_edge_keeps_alpha`.
- [x] 2.2 Generate `web/packages/tokens/dist/tokens.css` with the README names (`--surface-raised`, `--space-4`, `--focus-ring`), `typography.css` classes (light under `:root, [data-theme="light"]`, dark under `[data-theme="dark"]` and the `prefers-color-scheme` query guarded by `:not([data-theme="light"])`, more-contrast under `[data-contrast="more"]` and `prefers-contrast: more`) and `tokens.ts`; prove with failing tests `css.test.ts::names_match_design_system`, `css.test.ts::typography_classes_generated`, `css.test.ts::dark_query_skipped_when_light_forced`, `css.test.ts::contrast_more_selector_present`, `ts.test.ts::exports_every_role_per_theme`.
- [x] 2.3 Generate the pure Dart package `clients/packages/stube_tokens` (`StubeColors.light`/`dark` with camelCase fields as ARGB `int` colours, `StubeText`, font family names, `double` dimensions, `Duration`, cubic control points) and add it to the `clients/pubspec.yaml` workspace; prove with failing tests `web/tools/tokens/test/dart.test.ts::hex_becomes_argb_int` and `clients/packages/stube_tokens/test/tokens_test.dart::light_surface_raised_matches_source`.
- [x] 2.4 Add `design/tokens/contrast-pairs.json` (every pair named in a handoff `$description`) and the WCAG contrast check, plus `make tokens` and `make tokens-check` (drift diff) in `make check`; prove with failing tests `contrast.test.ts::fails_text_pair_below_4_5`, `contrast.test.ts::fails_focus_ring_below_3`, and `make tokens-check` failing after editing a source without regenerating.
- [x] 2.5 Add the hand-written `design/tokens/shell.tokens.json` and `semantic.contrast-more.tokens.json` (D19) and the sync and completeness checks in `make tokens-check` (fresh import equals the committed files, no hand-written token shadows a handoff name, every alias resolves in every theme, no cycles); prove with failing tests `sync.test.ts::stale_import_names_first_differing_token`, `sync.test.ts::shell_token_shadowing_handoff_fails`, `roles.test.ts::fails_on_missing_dark_role`, `roles.test.ts::fails_on_alias_cycle`.
- [x] 2.6 Vendor Atkinson Hyperlegible Next (variable, latin and latin-ext) and Atkinson Hyperlegible Mono (variable, latin) woff2 files with `OFL.txt` and `fonts.lock.json` in `web/packages/tokens/fonts/`, generate `@font-face` rules (`font-display: swap`, `unicode-range`), and check the hashes in `make tokens-check`; prove with failing tests `fonts.test.ts::hash_mismatch_fails`, `fonts.test.ts::missing_licence_fails`, `css.test.ts::font_face_per_subset`.

## 3. Icon registry

Requires: core-foundation group 16 ("Household modules: storage and service (`stube-sdk`, `stube-db`)")

- [x] 3.1 Pin `lucide-static` in the pnpm catalog, add `design/icons/icons.json` (Stube name → Lucide name for the initial set of design D19), `design/icons/custom/` for names Lucide lacks, Lucide's ISC notice next to `@stube/tokens` and `stube_tokens`, and the icon generator and checker (24×24 `viewBox`, rewritten to `currentColor`, `fill="none"`, stroke 1.75; no `<script>`, event attributes, literal colours or external references); prove with failing tests `web/tools/tokens/test/icons.test.ts::maps_files_to_lucide_folder`, `unknown_lucide_name_fails`, `stroke_width_is_1_75`, `rejects_script_element`, `rejects_onload_attribute`, `rejects_external_href`, `rejects_literal_fill`, `missing_isc_notice_fails`.
- [x] 3.2 Generate the sprite and `IconName` type in `@stube/tokens`, `server/crates/stube-sdk/src/icons.rs` (`icons::NAMES`) and `stube_tokens/lib/src/icons.g.dart`; prove with failing tests `icons.test.ts::sprite_has_symbol_per_file`, `web/packages/tokens/test/icon-name.test-d.ts::unknown_name_is_type_error`, and Rust `icons::tests::names_sorted_and_unique`.
- [x] 3.3 Amendment C4: the `ClientSurface` validator refuses a nav icon outside `icons::NAMES`; document the rule on `NavEntry` (`ObjectSummary` does not exist yet, so core-foundation 19.1 carries the rule for `ObjectSummary.icon`); prove with failing test `contributions::tests::unknown_nav_icon_is_refused`.

## 4. `@stube/sdk`: contract and helpers

- [x] 4.1 Add the contract types of design D3 (`ModuleBundle`, `MountHandle`, `ModuleContext`, `BackgroundContext`, `WindowHandle`, `Intent`, `ObjectRef`, `DragAndDrop`, `BackgroundControl`, `EventAccess`) and `CONTRACT_VERSION = "1.0.0"`, including `ctx.progress`, `session.kind` and `dnd.pointerDrag`; prove with failing type tests `web/packages/sdk/test/contract.test-d.ts::module_context_exposes_window_handle`, `background_context_has_no_window`, `on_before_close_accepts_async_guard`, `contract_version_is_string`, `progress_accepts_null_to_end`.
- [x] 4.2 Add `isGlobalId`, `parseObjectPayload` and `serializeObjectPayload` (version 1, 1–1,000 items, ≤ 256 KiB, id/type agreement); prove with failing tests `payload.test.ts::round_trips`, `rejects_type_mismatch`, `rejects_more_than_1000_items`, `rejects_over_256_kib`, `rejects_unknown_version`.
- [x] 4.3 Add client-route matching for module-qualified `ClientSurface` patterns (`/files/folder/{id}`), prefix stripping to module-relative paths and back, and `ProblemError` parsing of `application/problem+json`; prove with failing tests `routes.test.ts::fills_id_placeholder`, `routes.test.ts::matches_deep_link_to_module_route`, `routes.test.ts::strips_and_restores_module_prefix`, `routes.test.ts::module_root_maps_to_slash`, `problem.test.ts::keeps_type_title_status_detail_and_pointers`.
- [x] 4.4 Add `@stube/sdk/testing` with `createTestContext` (records window, navigation, toast and drag-and-drop calls; serves API fixtures); prove with failing test `testing.test.ts::records_navigate_and_set_title`.
- [x] 4.5 Add `stube_sdk::WEB_CONTRACT_VERSION` and a Rust test that reads the SDK's version source; prove with failing test `web_contract::tests::matches_sdk_package_version`. Assert the SDK build output has no framework import with failing test `build.test.ts::output_imports_no_framework`.

## 5. Typed API client

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"); api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [x] 5.1 Generate `web/packages/sdk/src/generated/openapi.d.ts` with `openapi-typescript` from `server/openapi.json` in `make api-client`, and diff it in `make api-check`; prove with failing test `generated.test-d.ts::household_modules_path_is_typed` and `make api-check` failing when the generated file is stale.
- [x] 5.2 Add `createApiClient<Paths>(api)` that sends through `ctx.api.fetch` and throws `ProblemError`; prove with failing tests `client.test.ts::validation_problem_becomes_problem_error_with_pointer`, `client.test.ts::forbidden_throws_without_parsing_data`.

## 6. `@stube/vite-plugin`

- [x] 6.1 Library build of `src/index.ts` with content-hashed names, ES2022, Svelte `css: "external"`, and `dist/stube-bundle.json` (design D5 metadata and file list); prove with failing tests against fixture `web/packages/vite-plugin/test/fixtures/shared-module`: `plugin.test.ts::writes_bundle_metadata`, `plugin.test.ts::emits_component_css_as_file`.
- [x] 6.2 Runtime modes and import allow-list: `shared` externalises the specifiers from `@stube/sdk/shared-specifiers.json` and records the resolved Svelte version; `bundled` externalises only `@stube/sdk`; refuse shell sources, `/assets/` and `/ui/` URLs and unmapped `svelte/*` subpaths; prove with failing tests `shared_mode_keeps_bare_svelte_imports`, `bundled_mode_externalises_only_sdk`, `rejects_shell_import`, `rejects_unmapped_svelte_subpath`, `fails_on_svelte_version_drift`.
- [x] 6.3 Gzip budgets (default 60 KB) and the dev-server proxy to `STUBE_DEV_SERVER`; prove with failing tests `budget.test.ts::fails_over_budget_with_sizes`, `dev.test.ts::proxies_api_bff_and_ui`.
- [x] 6.4 Add a "Web UI for a module" section to `.claude/skills/stube-ui/SKILL.md` (project layout `server/crates/stube-<module>/web/`, plugin options, runtime modes, budgets); verify the documented `pnpm --filter <module> build` command produces `stube-bundle.json` in the fixture.

## 7. `WebBundle` contribution and `stube-web-embed`

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)")

- [x] 7.1 Add `WebBundle`, `WebFile`, `WebBundleMeta`, `Runtime`, `WindowDefaults`, `BackgroundDecl` (with optional `autostart`) to `stube-sdk` (`#[non_exhaustive]`, const constructors, docs; additive, and part of module contract 1.0.0 because additions before the first release do not bump `MODULE_CONTRACT_VERSION`); prove with failing tests `web::tests::bundle_key_is_module_id` and `contributions::tests::second_web_bundle_is_refused`.
- [x] 7.2 Create helper crate `server/crates/stube-web-embed` (`kind = "helper"`) with the proc macro `bundle!("web/dist")` and `track()` for `build.rs`; prove with failing tests `tests/embed.rs::embeds_every_listed_file`, `tests/embed.rs::missing_dist_yields_unbuilt_bundle` and trybuild compile-fail case `ui/missing_dist_required.rs` (with `STUBE_WEB_REQUIRED=1`).
- [x] 7.3 Amendment C1: reserve module ids `web` and `system`; prove with failing test `registry::tests::web_and_system_ids_are_reserved`.
- [x] 7.4 Update `.claude/skills/stube-module/SKILL.md` (contribution table row `WebBundle`, the `web/` project, `build.rs`) and `.claude/skills/stube-core-extension/SKILL.md` (web contract versioning next to the Rust contract); verify the architecture check passes for a module crate that depends on `stube-web-embed`.

## 8. `stube-web`: crate, configuration and shell serving

Requires: core-foundation group 3 ("Configuration (`stube`)"); core-foundation group 11 ("Server startup and readiness (`stube`)"); core-foundation group 12 ("Module lifecycle in the server (`stube`)")

- [x] 8.1 Create `server/crates/stube-web` (`kind = "core"`) registering `[web]` (`dev_origins`); prove with failing tests `config::tests::dev_origins_refused_for_non_loopback_public_url` and `config::tests::unknown_web_key_fails_startup`.
- [x] 8.2 Embed `web/shell/dist` and serve `GET /`, `GET /app/{*path}` and `/assets/{file}` with the design D2 headers; compute the import-map hash at startup; prove with failing tests `serve::tests::index_csp_contains_import_map_hash`, `serve::tests::app_paths_serve_index_with_no_cache`, `serve::tests::assets_are_immutable_and_nosniff`, `serve::tests::index_has_coop_and_referrer_policy`.
- [x] 8.3 Merge `Web::router()` in the `stube` binary; prove with failing test `tests/app.rs::shell_served_at_root_without_auth`.

## 9. `stube-web`: bundle serving and validation

Requires: core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)")

- [x] 9.1 Register the `WebBundle` validator (design D5 rules); prove with failing tests `validator::tests::refuses_contract_mismatch`, `refuses_svelte_mismatch_naming_both_versions`, `refuses_path_escape`, `refuses_missing_entry`, `refuses_foreign_module_id`, `refuses_unknown_background_slot`, `unbuilt_bundle_only_warns`, `second_autostart_mini_player_only_warns`.
- [x] 9.2 Serve `/ui/modules/{id}/{file}` with the content-type allow-list and immutable caching, 404 for unknown files and instance-disabled modules; prove with failing tests `bundles::tests::entry_is_text_javascript_immutable`, `unknown_file_is_404`, `instance_disabled_module_is_404`.
- [x] 9.3 Serve `/manifest.webmanifest` and `/sw.js` from the shell build; prove with failing tests `pwa::tests::manifest_scope_and_start_url_are_root`, `pwa::tests::service_worker_is_no_cache`.

## 10. UI manifest endpoint

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)"); api-gateway group 7 ("stube-gateway: household binding and module enablement (scope `server`)"); identity group 14 ("Token verifier, revocation, introspection"); mcp-host group 6 ("Core tools and parity harness")

- [x] 10.1 `GET /api/v1/ui/manifest` (`RouteSpec`, `core:read`, `User` only) with build id, `import_map` (byte-identical to the one in `index.html`), modules, surfaces, bundles, `authorized`, `system_apps` by role and flag, and features from discovery; prove with failing tests `stube-web/tests/ui_manifest.rs::member_sees_enabled_modules_with_bundles`, `import_map_equals_shell_document`, `owner_gets_admin_system_app`, `missing_module_scope_marks_unauthorized`, `unbuilt_bundle_listed_with_reason`, `link_principal_is_forbidden`, `instance_admin_token_is_household_required`, `unauthenticated_is_401`.
- [x] 10.2 `ETag`, `Cache-Control: private, no-cache` and 304; prove with failing test `stube-web/tests/ui_manifest.rs::matching_if_none_match_is_304`.
- [ ] 10.3 REST-only check; prove with failing test `tests/parity.rs::no_ui_tools_and_module_list_matches_core_list_modules`.

## 11. Desktop state

Requires: api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); jobs-and-events group 13 ("Router and delivery lanes"); identity group 27 ("Household, membership and token events")

- [x] 11.1 Migration `core/web` 2 (`core.web_desktops`) and the state JSON Schema; prove with failing tests `migrations::tests::web_desktops_is_tenant_isolated`, `desktop::tests::rejects_25_windows_with_pointer`, `desktop::tests::rejects_route_over_2048_chars`.
- [x] 11.2 `GET` and `PUT /api/v1/ui/desktop` (`Replay`, 64 KiB limit, `If-Match`); prove with failing tests `tests/desktop.rs::default_state_without_row`, `put_then_get_round_trips_with_etag`, `stale_if_match_is_412`, `oversized_body_is_413`, `retry_with_same_key_replays`, `reused_key_other_body_is_422`, `link_principal_is_forbidden`, `instance_admin_token_is_household_required`, `missing_write_scope_is_forbidden`, `households_are_isolated`.
- [ ] 11.3 Subscribers for `dev.stube.core.household.deleted` and `dev.stube.core.membership.removed`; prove with failing tests `purge::tests::household_deleted_removes_its_rows`, `purge::tests::membership_removed_removes_account_row`.

## 12. Identity amendments for the web client

Requires: identity group 6 ("Sessions and login pages"); identity group 10 ("Client registry and dynamic registration"); identity group 13 ("Token endpoint: code, refresh, ID token"); identity group 17 ("Token exchange and service accounts"); identity group 21 ("`/api/v1/me` endpoints")

- [x] 12.1 Amendment I1: preregister `stube-web` (first-party, confidential without a secret, so only in-process authentication, redirect `<public_url>/bff/callback`, not deletable); prove with failing tests `stube-identity/tests/web_client.rs::stube_web_shows_continue_as_page`, `stube_web_code_rejected_on_http_token_endpoint`, `stube_web_cannot_be_deleted` (`stube_web_rejected_on_revoke_and_introspect` moves to 12.6: those endpoints come with identity group 14).
- [x] 12.2 Amendment I2, first part: `Identity::web_token_service()` with `exchange_code`, on the same code path as `/oauth/token`, returning the authorization request's nonce in place of an ID token (the exchange never leaves the process); prove with failing tests `stube-identity/tests/web_client.rs::code_exchange_matches_http_grant_claims`, `exchange_code_refuses_other_clients_codes_and_wrong_verifiers`.
- [x] 12.3 Amendment I3: scope narrowing for `stube-web`; prove with failing tests `scopes::tests::stube_web_member_gets_no_core_admin`, `stube_web_drops_disabled_module_scope`, `other_clients_still_get_invalid_scope`.
- [x] 12.4 Amendments I4 and I5: `/me/sessions` lists the `stube-web` grant and deleting it revokes the family; `WebTokenService::end_browser_session`; prove with failing tests `tests/me_sessions.rs::web_grant_listed_and_deletable`, `tests/sessions.rs::end_browser_session_deletes_row`.
- [x] 12.5 Amendment I2, `refresh` on identity's `refresh_token` grant code (Requires identity group 13); prove with failing tests `tests/web_client.rs::refresh_reuse_revokes_family`, `refresh_refuses_other_clients_tokens`.
- [x] 12.6 Amendment I2, `revoke` on identity's revocation code (Requires identity group 14); prove with failing tests `tests/web_client.rs::revoke_ends_the_family`, `stube_web_rejected_on_revoke_and_introspect`.
- [ ] 12.7 Amendment I2, rest: `switch_household` on identity's exchange code (Requires identity group 17), and the `token.revoked` event of `revoke` (Requires identity group 27, which publishes it for `/oauth/revoke`); prove with failing tests `tests/web_client.rs::switch_household_requires_membership` and `revoke_emits_token_revoked` (amended: `switch_household` and its test landed with task 15.2; the `token.revoked` event still waits on identity group 27)

## 13. BFF sign-in

Requires: core-foundation group 10 ("Sealing (`stube-sdk`, `stube-db`)"); identity group 12 ("Authorization endpoint, prompt and consent"); client-architecture group 12 ("Identity amendments for the web client", tasks 12.1 and 12.2 only)

- [x] 13.1 Migration `core/web` 1 (`core.web_sessions`, instance scope only; it lands before group 11, whose `core.web_desktops` becomes migration 2); prove with failing test `migrations::tests::web_sessions_invisible_to_household_tx`.
- [x] 13.2 `GET /bff/login` (return-target validation, sealed Lax flow cookie, at most 3, scopes and `max_age` per purpose, PKCE S256); prove with failing tests `bff::return_to::tests::return_to_rejects_protocol_relative_and_backslash`, `return_to_rejects_dot_segments`, `return_to_rejects_encoded_dot_segments_and_separators`, `return_to_rejects_control_characters`, `return_to_keeps_valid_deep_link_with_query`, `bff::login::tests::flow_cookie_is_sealed_host_prefixed_lax`, `fourth_flow_drops_oldest`, `admin_purpose_requests_instance_admin_with_max_age_0`, `unknown_purpose_or_mode_is_refused`.
- [x] 13.3 `GET /bff/callback` (state match, code exchange, nonce, session row, Strict cookie, redirect and popup pages, generic and no-household error pages); prove with failing tests `bff::tests::callback_location_equals_validated_string` (moved from 13.2: the callback sends the redirect), `tests/bff_login.rs::passkey_login_sets_strict_cookie_and_redirects`, `state_without_flow_cookie_creates_no_session`, `reused_callback_creates_no_session`, `account_without_household_sees_reason`, `responses_never_contain_tokens`.
- [x] 13.4 `GET /bff/session`; prove with failing tests `tests/bff_login.rs::session_returns_csrf_token`, `session_names_role_and_scopes`, `session_without_cookie_is_401_problem`.

## 14. Gateway: web-session authentication and CSRF

Requires: api-gateway group 6 ("stube-gateway: authentication and scopes (scope `server`)"); client-architecture group 13 ("BFF sign-in", for task 14.3 only)

- [x] 14.1 Amendment A1: `AuthMethods::BearerOrWebSession` (REST default, refused on protocol routes), `WebSessionAuthenticator` (every session rejected until one is registered), cookie resolution in `Authenticate` with the `Sec-Fetch-Site` rule; prove with failing tests `auth::tests::cookie_used_without_authorization_header`, `bearer_wins_over_cookie`, `protocol_routes_ignore_cookie`, `cross_site_fetch_ignores_cookie`, `fetch_site_none_only_for_safe_methods`, `without_an_authenticator_every_session_is_rejected`, `startup_refuses_a_web_origin_no_browser_sends`, `table::tests::startup_refuses_web_session_on_protocol_spec`.
- [x] 14.2 Amendment A2: CSRF layer answering `urn:stube:problem:web:csrf-failed`; prove with failing tests `csrf::tests::missing_header_is_403_csrf_failed`, `wrong_origin_without_fetch_metadata_is_403`, `valid_token_passes`, `bearer_requests_skip_csrf`, `only_get_and_head_skip_the_check`.
- [x] 14.3 `stube-web` implements the authenticator (cached access token, admin family for `/api/v1/admin/`, idle expiry, throttled `last_seen_at`) and registers it; prove with failing tests `tests/bff_api.rs::cookie_request_has_stube_web_principal`, `admin_path_uses_admin_family`, `expired_session_is_401_and_row_deleted`, `mcp_ignores_cookie` (on a bearer-only gateway route, as mcp-host's `/mcp` layer authenticates).

## 15. BFF refresh, switching, step-up and sign-out

Requires: client-architecture group 14 ("Gateway: web-session authentication and CSRF"); client-architecture group 12 ("Identity amendments for the web client")

- [x] 15.1 Serialised refresh (row lock plus single-flight, store before use; built with 14.3); prove with failing tests `tests/bff_api.rs::burst_of_20_refreshes_once`, `tests/bff_api.rs::invalid_grant_deletes_session`.
- [x] 15.2 `POST /bff/household` (Requires task 12.7 of this change); prove with failing tests `tests/bff_switch.rs::switch_to_member_household`, `foreign_household_is_404_and_binding_kept`, `retry_does_not_exchange_twice`, `missing_csrf_is_403`.
- [x] 15.3 `step_up`, `scope` and `admin` purposes in the callback; prove with failing tests `tests/bff_login.rs::step_up_replaces_family_and_revokes_old`, `admin_family_stored_beside_household_family`, `non_admin_admin_family_gets_403_on_admin_api`.
- [x] 15.4 The hourly expiry sweeper; prove with failing test `bff::sweeper::tests::deletes_idle_and_absolute_expired`.
- [x] 15.5 `POST /bff/logout` (Requires identity group 14, task 14.2, and task 12.4 of this change); prove with failing tests `tests/bff_logout.rs::logout_revokes_families_and_ends_login_session`, `retried_logout_is_204`, `tests/bff_api.rs::revoked_grant_signs_browser_out_within_30s`.

## 16. Shell skeleton, boot and module loader

Requires: client-architecture group 10 ("UI manifest endpoint"); client-architecture group 14 ("Gateway: web-session authentication and CSRF")

- [x] 16.1 Create `web/shell` (Svelte 5, Vite) with the import map generated from Svelte's `exports`, `shared-specifiers.json` for `@stube/sdk`, the unsupported-browser page and an 80 KB initial budget; prove with failing tests `web/shell/test/importmap.test.ts::maps_every_svelte_export`, `writes_shared_specifiers_with_svelte_version`, `budget.test.ts::initial_load_within_80kb`.
- [x] 16.2 Boot: `/bff/session`, manifest, redirect to `/bff/login?return_to=<deep link>` on 401; prove with failing tests `boot.test.ts::redirects_to_login_with_return_to_on_401`, `boot.test.ts::loads_manifest_after_session`.
- [x] 16.3 Module loader: contract and runtime checks, one import per bundle, shadow-root host with bundle CSS, error panel, 5 s unmount timeout; prove with failing browser tests `loader.test.ts::imports_bundle_once_for_two_windows`, `mount_throw_shows_error_panel_only_in_its_window`, `refuses_contract_mismatch`, `module_css_does_not_leak_into_dock`, `slow_unmount_times_out`.

## 17. Shell implementation of `ModuleContext`

- [x] 17.1 `ctx.api.fetch` (same-origin, CSRF header, `Idempotency-Key` on unsafe methods, two retries with the same key) and step-up, admin and scope handling with the popup and `BroadcastChannel("stube-bff")`; prove with failing tests `api.test.ts::same_key_on_retry`, `csrf_header_only_on_unsafe_methods`, `step_up_problem_opens_dialog_then_retries_once`, `popup_blocked_falls_back_to_redirect_after_save`.
- [x] 17.2 Route, `navigate`, `onRouteChange`, window handle wiring (title, badge, close guard), `toast`, `signal`; prove with failing tests `context.test.ts::navigate_updates_route_and_deep_link`, `route_is_module_relative`, `close_guard_false_keeps_window`, `signal_aborts_after_unmount`.
- [x] 17.3 `ctx.objects.open` (resolve, deep link, `open_with` by MIME specificity, not-found toast) and `openModule`; prove with failing tests `objects.test.ts::open_with_prefers_specific_mime`, `invisible_object_toasts_not_found`, `single_window_module_is_focused`.
- [x] 17.4 A sign-in popup that looks closed no longer ends the wait: the shell keeps listening and offers Cancel; prove with failing tests `api.test.ts::popup_cut_off_by_an_opener_policy_still_answers_after_a_look_back`, `closed_popup_asks_the_person_who_is_back_whether_to_cancel` and `browser/reauth.test.ts::waiting_for_the_sign_in_window_only_offers_to_cancel`.

## 18. End-to-end harness and fixture modules

Requires: client-architecture group 16 ("Shell skeleton, boot and module loader")

- [ ] 18.1 Add `server/crates/stube-e2e-modules` (`kind = "module"`, behind the `e2e` feature, never in release builds) with modules `alpha` and `beta` whose web UIs offer drag sources, drop targets, a multi-window flag and a `mini-player` background surface; prove with failing test `tests/e2e_modules.rs::release_profile_excludes_e2e_modules`.
- [ ] 18.2 Add `web/e2e` (Playwright, Chromium, Firefox, WebKit) starting a throwaway server like the `verify` skill (temporary Postgres, free port, test accounts, cleanup on failure) and the CI `e2e` job; prove with failing test `e2e/signin.spec.ts::passkey_sign_in_reaches_desktop` (virtual authenticator).

## 19. Window manager

- [x] 19.1 Pure state machine in `web/shell/src/wm/`: cascade placement, MRU focus, move clamping, minimum size, snap zones and restore, maximise, minimise, multi-window rules, 24-window limit, viewport re-clamp; prove with failing tests `wm.test.ts::cascades_by_32px`, `focus_raises_and_records_mru`, `title_bar_stays_reachable`, `resize_stops_at_min_size`, `snap_left_fills_half`, `moving_snapped_restores_size`, `maximise_excludes_dock_and_mini_player`, `single_window_app_focuses_existing`, `twenty_fifth_window_refused`, `viewport_shrink_reclamps`.
- [x] 19.2 Window frame components (title bar with the window-menu icon button and monochrome controls, `size.resize-edge` edges and corner grip, snap preview, error panel) bound to the state machine; prove with failing browser tests `window.test.ts::title_bar_double_click_toggles_maximise`, `corner_drag_resizes`.
- [ ] 19.3 Prove window snapping in real browsers with e2e `e2e/windows.spec.ts::snap_left_by_drag`. Blocked on group 18 (the Playwright harness).

## 20. Dock, launcher apps and account menu

Requires: identity group 21 ("`/api/v1/me` endpoints")

- [x] 20.1 Dock (pinned, running, badges, multi-window popover, `Mod`/middle click for a new window, a `position` prop; the stored position preference arrives with 21.1); prove with failing tests `dock.test.ts::running_unpinned_app_appears_until_closed`, `badge_sums_per_app`, `mod_click_opens_second_window`, `several_windows_list_on_click`.
- [x] 20.2 Launcher apps section (filter, Enter opens or focuses, Admin only when listed) and the account menu (households from `/api/v1/me/households`, switch through `POST /bff/household` then reload, sign out; system apps are listed now and open once groups 30, 31 and 34 add them, until then choosing one shows a notice); prove with failing tests `launcher.test.ts::filters_apps_by_substring`, `admin_hidden_for_member_manifest`, `account-menu.test.ts::switch_posts_household_then_reloads`.
- [x] 20.3 Empty-desktop hint: "No apps open" with a launcher button while no window is open; "No apps yet" with Admin for those who may use it, or advice to ask an admin; prove with failing tests `empty-desktop.test.ts::launcher_button_without_windows`, `hidden_while_a_window_is_open`, `no_apps_offers_admin_to_admins`, `no_apps_asks_members_to_ask_an_admin`.

## 21. Desktop persistence, deep links and update detection

Requires: client-architecture group 11 ("Desktop state")

- [x] 21.1 Save 2 s after changes and on hide with `keepalive`; restore, dropping apps missing from the manifest and re-clamping; never save a desktop that could not be read; prove with failing tests `persist.test.ts::debounces_saves_by_2s`, `saves_on_visibility_hidden_with_keepalive`, `restore_drops_unknown_apps`, `shell.test.ts::never_saves_a_desktop_it_could_not_read`.
- [x] 21.2 URL sync with `replaceState`, deep-link opening, notice for apps not in the household, and `/?open=<global id>` (resolve, open, replace the URL); prove with failing tests `deeplink.test.ts::opens_module_route_from_app_path`, `unavailable_app_shows_notice`, `open_query_resolves_and_opens_window`, `open_query_for_invisible_object_toasts_not_found`, `open_query_is_removed_from_url`.
- [x] 21.3 Manifest refresh rules and the "Stube was updated" notice; "turned off" state for removed modules; prove with failing tests `updates.test.ts::changed_build_shows_reload_notice_without_reloading`, `removed_module_marks_windows_turned_off`.
- [ ] 21.4 Prove desktop persistence in real browsers with e2e `e2e/desktop.spec.ts::layout_survives_reload`. Blocked on group 18 (the Playwright harness).
- [x] 21.9 Back closes an open dialog first (launcher, search, sheets, viewers) and never leaves Stube while one is open; the full-page launcher has a Close button; prove with failing tests `dialog-back.test.ts::back_closes_the_dialog_and_stays_on_the_screen`, `back.test.ts::closing_the_launcher_is_not_a_step_home` and `back.test.ts::the_full_page_launcher_has_a_close_button`.
- [x] 21.10 No launcher entry for a system app without a view; `/app/settings` and `/app/admin` open Settings and Admin; a browser on an unknown address gets a page; prove with failing tests `launcher.test.ts::offers_no_search_app`, `deeplink.test.ts::settings_and_admin_answer_to_their_short_addresses` and `lib.rs::a_browser_on_an_unknown_address_gets_a_page_and_a_client_the_problem`.
- [x] 21.11 Notifications, search results, app entries and apps opening another keep unfinished input, as links do, and a field in a search landmark counts as search; prove with failing tests `deeplink.test.ts::opening_an_item_or_an_app_keeps_the_input_of_the_only_window`, `deeplink.test.ts::an_app_entry_of_the_launcher_keeps_the_input_of_a_window` and, in real Chromium, `browser/window.test.ts` ("unfinished input in a window"); the notice offers "Open anyway", proven by `deeplink.test.ts::open_anyway_moves_the_only_window_once_the_person_chooses_to`.

## 22. Shared event stream

Requires: jobs-and-events group 16 ("SSE stream basics"); jobs-and-events group 18 ("SSE resume, reset and CloudEvents")

- [ ] 22.1 One `EventSource("/api/v1/events?types=dev.stube.core.notification.*")`, leader election with Web Locks, relay over `BroadcastChannel("stube-events")`, takeover with the last id, per-tab fallback, `ctx.events.subscribe`, resync on `reset`; prove with failing tests `events.test.ts::one_stream_for_three_tabs`, `takeover_sends_last_event_id`, `falls_back_without_web_locks`, `reset_tells_subscribers_to_resync`, `stream_requests_notification_types`, `cloudevents_reach_tray_not_modules`.

  Postponed, with jobs-and-events groups 16–18: about 3,500 lines for little that a person notices beyond the periodic checks (Photos web on return and every 30–60 s, Files web every 10 s). Do not start without sizing it again. Order when it is taken up: a new photo or album change appears in an open Photos window without a reload, then a changed file list in Files, then the "New" counts on shared albums. Findings to settle first: there is no SSE route; Photos events name no collection, and a job cannot publish one that does; jobs-and-events group 17 revalidates on `dev.stube.core.token.revoked`, which nothing publishes.

## 23. Keyboard model and accessibility

- [x] 23.1 Shell shortcuts with text-field exemptions, window menu with keyboard move and resize, the shortcut overview; prove with failing tests `keys.test.ts::alt_backtick_cycles_mru`, `shortcuts_ignored_in_text_field_except_mod_k_and_escape`, `window_menu_moves_10px_per_arrow`.
- [x] 23.2 F6 regions without focus traps, focus restore, live-region announcements, `inert` minimised windows, reduced-motion and contrast attributes from preferences and media queries; prove with failing tests `a11y.test.ts::f6_cycles_regions`, `tab_leaves_window_at_last_control`, `closing_last_window_focuses_dock`, `announces_window_open`, `minimised_window_is_inert`, `reduced_motion_disables_animation`.
- [ ] 23.3 Prove the keyboard model and accessibility in real browsers with e2e `e2e/keyboard.spec.ts::every_listed_shortcut_works` and `e2e/axe.spec.ts::desktop_launcher_and_tray_have_no_violations`. Blocked on group 18 (the Playwright harness).

## 24. Drag and drop and Send to

Requires: client-architecture group 18 ("End-to-end harness and fixture modules")

- [ ] 24.1 `ctx.dnd.draggable` and `dropTarget` with type-filtered highlighting, payload validation, `text/uri-list` and `text/plain`; prove with failing browser tests `dnd.test.ts::forged_payload_not_delivered`, `unaccepted_type_not_highlighted`, `sets_uri_list_and_plain_text`, and e2e `e2e/dnd.spec.ts::alpha_item_dropped_on_beta_target`.
- [ ] 24.2 "Send to…" dialog (`ctx.dnd.offer`, `Mod+Shift+S`) and OS-file drops on the desktop with share-target choice and navigation prevention; prove with failing tests `send-to.test.ts::lists_only_targets_accepting_every_item`, `no_target_message`, `desktop-drop.test.ts::opens_share_intent_with_files`, `drop_outside_target_does_not_navigate`.

## 25. Background surfaces and mini-player host

Requires: client-architecture group 18 ("End-to-end harness and fixture modules")

- [ ] 25.1 `ctx.background.start/stop/running`, `surface.onInput`, slot replacement, undeclared-surface failure, host region in the dock and above the compact bottom bar; prove with failing tests `background.test.ts::start_twice_delivers_input_without_remount`, `other_module_replaces_surface`, `undeclared_surface_rejects`, and e2e `e2e/mini-player.spec.ts::surface_survives_closing_last_window`.
- [x] 25.2 `ctx.progress` with the tray button and popover listing tasks (shown while a task runs, also without `features.notifications`), entries kept after the window closes and removed on `null`; prove with failing tests `progress.test.ts::task_survives_window_close`, `null_removes_entry`, `indeterminate_without_total`, `tray_button_only_while_task_runs_without_notifications`, `last_task_returns_focus_to_the_dock_only_if_the_tray_had_it`.
- [ ] 25.3 `autostart` surfaces mounted at boot without a window; prove with failing tests `background.test.ts::autostart_mounts_after_manifest_without_window`, `autostart_surface_may_close_itself`, and e2e `e2e/mini-player.spec.ts::autostart_shows_restored_player_after_reload`.

## 26. Compact mode

- [x] 26.1 Breakpoint switching, fullscreen presentation, bottom bar with launcher, switcher, tray and account menu, history-based back, no desktop save, transitions both ways, 44 px targets; prove with failing tests `compact.test.ts::only_one_app_visible`, `back_returns_to_previous_screen`, `does_not_save_desktop`, `growing_viewport_turns_apps_into_windows_without_remount`.
- [ ] 26.2 Prove compact mode in real browsers with e2e `e2e/compact.spec.ts::phone_390x844_flow`. Blocked on group 18 (the Playwright harness).
- [x] 26.3 Names under the bottom-bar icons and a mark on what is in front; prove with `test/browser/german.test.ts` (`names_every_control_of_the_phone_bar_in_%s`, `marks_what_is_in_front_on_the_phone_bar`).

## 27. `@stube/ui`: controls and feedback

- [x] 27.1 `Button`, `IconButton` (required `label`), `Switch`, `Checkbox`, `RadioGroup`, `TextField` (description and error wiring, problem pointers), `Select`; prove with failing tests per component (`<name>.test.ts::keyboard_and_roles`, `<name>.test.ts::axe_clean`) and `icon-button.test-d.ts::label_is_required`.
- [x] 27.2 `ProgressBar`, `Spinner`, `EmptyState`, `ProblemView` (by problem `type`); prove with failing tests `problem-view.test.ts::chooses_actions_by_type_not_status`, `problem-view.test.ts::axe_clean`.

## 28. `@stube/ui`: overlays, collections and forms

- [x] 28.1 `MenuButton`/`Menu`, `Dialog`, `Popover`, `Tooltip`, `Tabs`, `Toolbar` using `popover` and `<dialog>`; prove with failing tests `menu.test.ts::enter_opens_arrow_moves_escape_returns_focus`, `dialog.test.ts::traps_focus_and_restores`, `toolbar.test.ts::roving_tabindex`, each with `axe_clean`.
- [x] 28.2 Virtualised `ListView` and `GridView` with selection, type-ahead and drag-source support, `Breadcrumbs`; prove with failing tests `list-view.test.ts::shift_arrow_extends_selection_and_announces`, `type_ahead_moves_focus`, `renders_only_visible_rows`.
- [x] 28.3 `SchemaForm` (design D21 subset, merge patch of changed keys, pointer errors, read-only fallback); prove with failing tests `schema-form.test.ts::sends_only_changed_keys`, `maps_validation_pointer_to_field`, `one_of_property_is_read_only_json`, `read_only_mode_sends_nothing`.
- [x] 28.4 Add the shared components, token roles and accessibility checklist to `.claude/skills/stube-ui/SKILL.md`; verify every component named there exists in `@stube/ui`.

## 29. Core amendments for settings schemas and deep links

Requires: core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"); core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)")

- [ ] 29.1 Amendment C2: `include=schema` on `GET /api/v1/settings/{module}` and `include_schema` on `core_get_settings`; prove with failing tests `tests/settings_api.rs::include_schema_returns_compiled_schemas`, `include_schema_link_principal_is_forbidden`, `include_schema_module_off_is_404`, `tests/parity.rs::core_get_settings_with_schema_matches_rest`.
- [ ] 29.2 Amendment C3: module-qualified `ClientSurface` routes checked by the validator, deep-link format and `stube_sdk::testing::assert_deep_links_match_surface`; prove with failing tests `surface::tests::route_without_module_prefix_is_refused`, `surface::tests::module_root_route_is_accepted`, `surface::tests::route_with_longer_first_segment_is_refused`, `testing::tests::deep_link_outside_surface_routes_fails`, `testing::tests::deep_link_with_other_module_prefix_fails`.

## 30. Settings app

Requires: identity group 15 ("Personal access tokens and app passwords"); identity group 21 ("`/api/v1/me` endpoints"); core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)"); client-architecture group 29 ("Core amendments for settings schemas and deep links"); blob-storage group 14 ("Quotas, usage API and MCP tool")

- [ ] 30.1 Profile, Security (passkeys with WebAuthn, password with TOTP, recovery codes, linked identities), Sessions and devices (current one marked); prove with failing tests `settings/security.test.ts::passkey_registration_needs_step_up_then_succeeds`, `settings/sessions.test.ts::marks_current_and_ends_other`, and e2e `e2e/settings.spec.ts::end_other_session_signs_it_out`.
- [ ] 30.2 App passwords and tokens (shown once, protocol URLs from discovery), Households (switch, leave, create when allowed), My data (export, delete account); prove with failing tests `settings/app-passwords.test.ts::secret_shown_once_with_music_url`, `settings/households.test.ts::leave_calls_delete_own_membership`, and e2e `e2e/settings.spec.ts::app_password_after_step_up_keeps_windows`.
- [ ] 30.3 Appearance (theme, contrast, motion, dock position into desktop `preferences`), Notifications toggle placeholder (hidden without `features.web_push`), Apps (module settings through `SchemaForm`, household read-only without manage); prove with failing tests `settings/appearance.test.ts::dark_theme_applies_and_persists`, `settings/apps.test.ts::member_household_section_read_only`, `settings/apps.test.ts::forbidden_patch_shows_problem_title`, and e2e `e2e/axe.spec.ts::settings_views_have_no_violations`.
- [x] 30.4 Storage section: the caller's usage meter from `GET /api/v1/storage/usage` (used, reserved, quota or "No limit set for your account"; household totals only when present); prove with failing tests `settings/storage.test.ts::meter_shows_used_of_quota`, `settings/storage.test.ts::no_limit_without_quota`, `settings/storage.test.ts::member_sees_no_household_totals`, `settings/storage.test.ts::problem_title_on_failure`.
- [x] 30.5 Settings frame: grouped list with icons, and below the compact breakpoint a list page that opens one section with a way back; Admin unchanged; prove with failing tests `settings/settings.test.ts::nav_is_grouped`, `browser/settings-frame.test.ts::phone_shows_the_list_then_one_section`, `browser/settings-frame.test.ts::deep_link_on_a_phone_has_a_way_back`.
- [x] 30.6 Settings sections: one title and one sentence, cards of rows, signing out everywhere, leaving and deleting last; prove with failing tests `settings/sections.test.ts::"… has one title and one sentence"`, `settings/sections.test.ts::leaving_a_household_comes_last`, `settings/sections.test.ts::signing_out_everywhere_comes_last`.

## 31. Admin app: household

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)"); core-foundation group 18 ("Module data purge (`stube`)"); identity group 22 ("`/api/v1/household`: household, members, invitations"); identity group 23 ("`/api/v1/household`: join rules, service accounts, recovery audit"); blob-storage group 14 ("Quotas, usage API and MCP tool"); search-and-activity group 11 ("Reindex")

- [ ] 31.1 Overview, Members (roles, removal), Invitations (link with copy, pending list, revoke); prove with failing tests `admin/members.test.ts::admin_cannot_offer_owner_role`, `admin/invitations.test.ts::shows_url_once_and_lists_pending`, `admin/invitations.test.ts::retry_reuses_idempotency_key`, and e2e `e2e/admin.spec.ts::member_deep_link_shows_forbidden`.
- [ ] 31.2 Apps on and off, purge with typed confirmation, Storage quotas and usage, Search language and reindex, join rules, recovery audit, household export and deletion; prove with failing tests `admin/apps.test.ts::purge_sent_only_after_typed_name`, `admin/storage.test.ts::quota_shown_next_to_usage`, `admin/search.test.ts::reindex_in_progress_problem_shown`, and e2e `e2e/axe.spec.ts::admin_household_views_have_no_violations`.

## 32. Instance storage overview and Admin app: instance

Requires: api-gateway group 11 ("Sealed cursors (scope `server`)"); identity group 24 ("`/api/v1/admin` instance administration"); blob-storage group 14 ("Quotas, usage API and MCP tool")

- [ ] 32.1 Amendment B1: `GET /api/v1/admin/storage`; prove with failing tests `tests/admin_storage.rs::instance_admin_lists_households_with_quota_and_usage`, `household_token_is_forbidden`, `cursor_pages_without_duplicates`.
- [ ] 32.2 Instance views (accounts, households with quota and usage, identity providers, join-rule approvals, clients) using the admin family; prove with failing tests `admin/instance.test.ts::no_member_identities_in_household_view`, `admin/instance.test.ts::owner_without_flag_sees_forbidden_title`, and e2e `e2e/admin.spec.ts::household_quota_after_admin_popup`.

## 33. Invitations by email

Requires: identity group 22 ("`/api/v1/household`: household, members, invitations"); notifications-and-outbound group 14 ("Identity: `AccountContacts` and invitation email"); client-architecture group 31 ("Admin app: household")

- [ ] 33.2 Optional email field in the Admin invitation form: `email: "queued"` confirms the queued email, 503 `urn:stube:problem:mail:not-configured` shows the problem's title and keeps the form, a retry reuses the `Idempotency-Key`; prove with failing tests `admin/invitations.test.ts::queued_email_is_confirmed`, `admin/invitations.test.ts::mail_not_configured_shows_problem_and_keeps_form`, `admin/invitations.test.ts::email_retry_reuses_idempotency_key`.

## 34. Search app and launcher results

Requires: search-and-activity group 10 ("Search REST, MCP and discovery")

- [x] 34.1 Launcher Results section (two-character minimum, 200 ms debounce, abort, eight results, plain-text snippets, problem title on failure); prove with failing tests in `browser/launcher.test.ts` named `one_request_after_fast_typing`, `aborts_previous_request`, `snippet_markup_rendered_as_text`, `rate_limited_problem_keeps_apps_working`, `opens_trip_results_by_deep_link` and `reopening_drops_revoked_results`.
- [ ] 34.2 Search app (query, type and facet filters, time range, mode when semantic spaces exist, cursor paging without duplicates, URL state, draggable results); prove with failing tests `search-app.test.ts::filter_by_type_updates_url`, `next_page_appends_without_duplicates`, `semantic_mode_hidden_without_spaces`, and e2e `e2e/search.spec.ts::bob_does_not_find_alices_private_file`.

## 35. Notifications tray and Web Push

The list without live updates is built first as notifications-and-outbound group 32 (design D13 there). This group adds live updates, toasts, the deep link and, with group 24, Web Push.

Requires: notifications-and-outbound group 17 ("`stube-notify`: list and detail over REST"); notifications-and-outbound group 18 ("`stube-notify`: read and dismiss over REST"); notifications-and-outbound group 19 ("`stube-notify`: preferences"); notifications-and-outbound group 24 ("Web Push: keys, discovery and subscription REST"); notifications-and-outbound group 27 ("Per-recipient event stream end to end"); client-architecture group 22 ("Shared event stream"); client-architecture group 25 ("Background surfaces and mini-player host")

- [ ] 35.1 Notifications in the tray (unread count from `dev.stube.core.notification.*` CloudEvent data, list, mark read, mark all, dismiss, open object, toast on new unread), hidden without the feature; prove with failing tests `tray.test.ts::created_event_increments_count_and_toasts`, `read_event_from_other_tab_updates_count`, `open_marks_read_and_opens_deep_link`, `hidden_without_feature`, `other_members_notifications_do_not_appear`.
- [ ] 35.2 `/?notifications=<id>` opens the tray with that notification focused and is removed from the URL; prove with failing tests `deeplink.test.ts::notifications_query_opens_tray`, `deeplink.test.ts::unknown_notification_opens_tray_without_focus`.
- [ ] 35.3 Service worker push and click handling (same-origin `/app/…`, `/?open=` and `/?notifications=` only; anything else opens `/`) and the Settings toggle that asks for permission only on click; prove with failing tests `sw.test.ts::foreign_link_opens_root`, `sw.test.ts::open_query_is_allowed`, `sw.test.ts::other_root_query_opens_root`, `sw.test.ts::focuses_existing_tab`, `settings/notifications.test.ts::no_permission_prompt_without_click`.

## 36. OpenAPI document and generated clients

Requires: api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [ ] 36.1 Regenerate the Dart client and the TypeScript types for the endpoints of groups 10, 11, 29, 32, 38 and 41, and update `stube_core` callers if any; verify `make api-check` and `dart test` in `clients/packages/stube_core` pass.

## 37. Verify skill and integration

- [ ] 37.1 Extend `.claude/skills/verify/SKILL.md`: check `GET /` (CSP with import-map hash), `/ui/modules/<id>/<entry>` from the manifest, `GET /api/v1/ui/manifest` with a `stube admin token`, `GET /bff/session` answering 401 without a cookie, `GET /s/` with the share page's headers, and `POST /bff/handoff` answering 401 without a bearer token; verify by running the skill against a throwaway server.
- [ ] 37.2 Run `make check` (including `web-check`, `tokens-check` and `api-check`), the Playwright suite and the project `verify` skill; all pass.

## 38. Public share page

Requires: authorization group 12 ("Share links: redemption"); identity group 25 ("Share-link tokens"); client-architecture group 9 ("`stube-web`: bundle serving and validation"); client-architecture group 17 ("Shell implementation of `ModuleContext`")

- [x] 38.1 Amendment Z1: the redeem response carries `token_type`, `expires_in`, `object` and `role` next to `access_token`; prove with failing test `links::tests::redeem_response_names_object_and_role` (amended: a unit test beside the other redeem tests; `expires_at` stays). Files leaves the space and the last writer out of what a link reads; prove with failing tests `tests/sharing/link_view.rs`. A route a link token reaches is classed in `server/crates/stube/tests/link_reach.rs`.
- [x] 38.2 Serve `GET /s/` (`share.html`, CSP with the import-map hash, `Referrer-Policy: no-referrer`, `X-Robots-Tag: noindex`) and `GET /ui/link-entry/{id}` (bundle metadata, 404 for unknown, instance-disabled and unbuilt modules); prove with failing tests `serve::tests::share_page_has_the_shells_headers_but_no_referrer`, `share_page::tests::link_entry_matches_manifest_bundle`, `share_page::tests::link_entry_for_disabled_module_is_404`.
- [x] 38.3 Share-page entry: redeem from the fragment with `credentials: "omit"`, password form on 401 `password_required`, 429 with `Retry-After`, 404 "not available", token, link token and password in memory only, renewal 60 s before expiry; prove with failing tests `share/redeem.test.ts::password_prompt_on_401`, `rate_limited_disables_form_until_retry_after`, `not_found_shows_unavailable`, `token_never_in_storage_cookie_or_url`, `renews_before_expiry`, `failed_renewal_unmounts` (amended: the three page states are proved in the browser, `web/shell/test/browser/share.test.ts`, and the storage test is in `share/context.test.ts`).
- [x] 38.4 Link context (D27): `session.kind = "link"`, fullscreen window, bearer `api.fetch` without CSRF header, `objects.open` limited to the link's module as an `open` intent, `openModule` and `background.start` reject, `dnd.pointerDrag` false; prove with failing tests `share/context.test.ts::api_fetch_sends_bearer_link_token`, `open_of_other_module_rejects`, `open_of_same_module_sets_intent`, `background_start_rejects`, and `password_link_mounts_fixture_module_in_link_mode` (amended: there is no end-to-end suite; it is a browser test in `web/shell/test/browser/share.test.ts`, which also proves that no request of the page sends a cookie, so a signed-in visitor's session is not used).
- [x] 38.5 Update `.claude/skills/stube-ui/SKILL.md` (link mode via `session.kind`) and the verify skill (`GET /s/`); verify `share_page_has_no_violations` passes (amended: an axe check in `web/shell/test/browser/share.test.ts`, as there is no end-to-end suite).
- [x] 38.6 Play large recordings through a link without holding them whole in memory and without the token in a URL (amended: the worker and its route only; the page is 38.7, saving is 38.9). Serve the `/s/` media worker (D27) from `stube-web`, matching only its media address, asking the owning page for the token on every request, answering with a new response and holding nothing; prove with failing tests `pwa::tests::share_worker_is_served_with_its_policy`, `share/media-worker.test.ts` and, in real Chromium, `share/media-worker-browser.test.ts` (ranges beyond 100 MB, a cancelled request closing the connection, beside the app's worker).
- [x] 38.7 Share page and Files: decide in one place whether the browser gets the worker (not Firefox, with the reason in a comment), add the optional `ctx.api.streamUrl` (web contract 1.5.0), fall back silently, unregister on leave and on finding a leftover, keep the usual messages when the link ends; prove with failing tests in `server/crates/stube-files/web/test/link-mode.test.ts` and, with the built page and Files app in Chromium, `web/shell/test/share/large-video-browser.test.ts` (a recording of 300 MiB read in ranges, twenty seeks, two links, two tabs while one leaves or opens, the app's worker beside it, an ended and a rate-limited link, no worker). Playback was first checked in Safari on the iOS 27.2 Simulator.
  - If seen again: in Safari (iOS 27.2 Simulator), switching links in one tab twice stayed on "Opening your link…". The cause was not found and it could not be brought back, so the change of 38.7 is not proven against it; the time limits only stop it lasting for good.
- [x] 38.8 Say in the guest documentation that the page uses a temporary helper in the browser that stores no files, and update the `stube-ui` skill (link mode); verify the docs build.
- [x] 38.9 Let a link's guest save large files and folders without the page holding them (amended: a form post instead of `showSaveFilePicker` or the worker, see D27). Serve the two `link-download` routes with `AuthMethods::LinkForm`; prove with failing tests `link_form::tests` in the gateway and `a_link_downloads_with_a_form_and_nothing_else_does` in `stube/tests/link_reach.rs`.
- [x] 38.9a Answer a guest's failed Save with a page that says why instead of an empty `204`; prove with `a_failed_save_says_why` in `link_form::tests`, `stube/tests/link_reach.rs` and `stube/tests/storage_away_answer.rs`.
- [x] 38.10 Share page and Files: check with a normal request first, so an ended link or a missing file is told on the page, then submit the form and clear its token field; say "Your browser takes care of the download." and start one download for two presses in a row. A guest's download no longer reads a blob. Prove with failing tests `share/save.test.ts` and the link downloads of `link-mode.test.ts` that nothing reads the body.
- [x] 38.11 Share page: its own words in German for a shared photo and, before the content is known, for any German browser; `lang` says which. Prove with failing tests `web/shell/test/browser/share-german.test.ts`.

## 39. Webview session handoff

Requires: identity group 17 ("Token exchange and service accounts"); client-architecture group 12 ("Identity amendments for the web client"); client-architecture group 15 ("BFF refresh, switching, step-up and sign-out")

- [x] 39.1 Amendment I7: `WebTokenService::exchange_handoff` and `parent_sid` on refresh families (identity migration 13), with cascading revocation; prove with failing tests `tests/web_token_service.rs::handoff_family_is_new_and_linked`, `tests/web_token_service.rs::revoking_parent_revokes_child`, `tests/web_token_service.rs::child_never_gets_instance_admin` (amended: the migration is identity's, not `core/web`'s; the same file also proves the denied variants, the `DELETE /me/sessions/{id}` and household-removal cascades, and that revoking the child leaves the parent; amended again: a parent's household switch revokes its children, proved by `tests/web_token_service.rs::switching_the_app_household_revokes_its_children`, with `same_household_refresh_keeps_children` and `reusing_the_parent_refresh_token_revokes_children` beside it).
- [x] 39.2 Migration `core/web` 3 (`core.web_handoffs`) and `POST /bff/handoff`; prove with failing tests `tests/handoff.rs::app_token_gets_code_stored_hashed`, `web_client_token_is_403_forbidden`, `token_without_core_read_is_403_forbidden`, `link_principal_is_403_forbidden`, `no_bearer_is_401_unauthenticated`, `eleventh_code_in_a_minute_is_429_rate_limited`, `retry_with_same_idempotency_key_mints_new_code`. (amended: the 10-per-minute limit is identity's new throttle bucket `web_handoff:account`, and `BffServices::new` takes identity's `/api` token verifier)
- [x] 39.3 `GET /bff/handoff` (single use, 60 s, code only in the `Stube-Handoff-Code` header, `Sec-Fetch-Site` rule, validated `return_to` including `/bff/handoff/done`) and the expired-code page; prove with failing tests `tests/handoff.rs::code_sets_cookie_and_redirects`, `second_use_renders_expired_page`, `code_after_60_s_is_refused`, `cross_site_load_sets_nothing`, `link_without_the_header_sets_nothing`, `query_code_is_no_proof`, `malformed_or_repeated_proof_spends_nothing`, `refusal_keeps_the_current_session`, `preflight_gets_no_cors_headers`, `foreign_return_to_falls_back_to_root`, `dot_segment_return_to_falls_back_to_root`, `app_sign_out_ends_web_session`, `sweeper_deletes_expired_codes`. (amended: `sweeper_deletes_expired_codes` is a unit test in `bff::sweeper::tests`, beside `deletes_idle_and_absolute_expired`; a failure of identity or the database after the code is spent renders a 503 "Sign-in unavailable" page instead of the expired page; also proven: `code_of_a_signed_out_app_session_is_refused`; security review of PR #993: `Sec-Fetch-Site: none` or absent does not prove the app's webview, since a link someone sends a victim arrives that way and would sign the victim in as the sender, so the redeem needs the custom header and a code in the query is refused, and the previous session is deleted only after the new one is stored)
- [x] 39.4 Contract statement for hosts: `@stube/sdk/testing` gains a host conformance suite that fails when a host's context lacks any member other than `dnd.draggable` or `dnd.dropTarget` (shape, version string and effect-free probes only; it cannot tell a no-op stub from an implementation); prove with failing tests `host-conformance.test.ts::shell_context_passes`, `host-conformance.test.ts::unsupported_offer_fails`, `host-conformance.test.ts::numeric_contract_version_fails`.
- [x] 39.5 Behavior check for `dnd.offer`: `checkHostBehavior` and `assertHostBehavior` call it against a controlled host fixture that replaces the real dialog (`HostProbes`) and fail when it throws or has no observable effect, except on a single-window host; prove with failing tests `host-conformance.test.ts::thrown_unsupported_offer_fails`, `noop_offer_fails`, `single_window_host_may_make_offer_a_noop`, `shape_check_never_calls_offer`.
- [ ] 39.6 Each host proves its behavior with the suite; the shell stays unproven until its implementations land. Requires 24.2 for `dnd.offer` (the shell's is a no-op stub today); events, background surfaces and progress need behavior probes of their own with 22.1, 25.1 and 25.2, and the share page and the mobile webview with their hosts; prove with failing tests `host-conformance.test.ts::shell_offer_reaches_send_to` (a `todo` until 24.2).

## 40. Admin app: system, mail and external storage

Requires: distribution group 10 ("Admin system endpoints"); notifications-and-outbound group 13 ("`stube-mail`: admin REST"); client-architecture group 32 ("Instance storage overview and Admin app: instance")
Requires: files group 36 ("Instance-admin mount API")

- [ ] 40.1 System section and the key-backup banner on every instance section (status, `rollback_window_ends_at`, acknowledgement with step-up and one retry with a fresh `Idempotency-Key` (design D16), 409 reload); prove with failing tests `admin/system.test.ts::banner_until_acknowledged`, `admin/system.test.ts::step_up_then_retry_once`, `admin/system.test.ts::conflict_reloads_status`, `admin/system.test.ts::household_owner_sees_forbidden_title`.
- [ ] 40.2 Mail section (status without credentials, test email with step-up, 502 `mail:delivery-failed` reason and 503 `mail:not-configured` titles); prove with failing tests `admin/mail.test.ts::shows_counts_and_no_password`, `admin/mail.test.ts::delivery_failed_shows_reason`, `admin/mail.test.ts::not_configured_shows_problem_title`.
- [ ] 40.3 External storage section (mounts without host paths, allowed households as a multi-select, config households locked, `PUT` with an `Idempotency-Key`, hidden on 404); prove with failing tests `admin/mounts.test.ts::lists_mounts_without_host_path`, `admin/mounts.test.ts::config_households_are_locked`, `admin/mounts.test.ts::save_retries_with_same_key`, `admin/mounts.test.ts::hidden_when_files_absent`, `admin/mounts.test.ts::household_owner_sees_forbidden_title`, and e2e `e2e/admin.spec.ts::allow_mount_for_household_after_admin_popup`.

## 41. Household Apps admin: content access

Requires: client-architecture group 10 ("UI manifest endpoint"); client-architecture group 31 ("Admin app: household")
Requires: files group 33 ("Core: content reads declaration and `read_for`")

- [ ] 41.1 `content_reads` on each module entry of the UI manifest; prove with failing tests `tests/ui_manifest.rs::lists_content_reads_from_module_manifest` and `tests/ui_manifest.rs::content_reads_empty_when_undeclared`.
- [x] 41.2 The household Apps admin shows each app's `content_reads` as the apps whose content it may read; prove with failing tests `admin/apps.test.ts::shows_content_reads_of_photos` and `admin/apps.test.ts::no_content_line_when_empty`.

## 42. Tab-scoped desktop layout and responsive system navigation

Requires: client-architecture group 11 ("Desktop state"); client-architecture group 30 ("Settings app"); client-architecture group 31 ("Admin app: household")

- [x] 42.1 Split window layout into signed-in tab session state and keep dock/appearance preferences account-persistent; prove with failing tests `persist.test.ts::layout_is_scoped_to_tab_and_identity_and_survives_reload`, `persist.test.ts::legacy_server_layout_is_ignored`, `persist.test.ts::server_persists_only_dock_and_appearance`, `account-menu.test.ts::sign_out_clears_session_layout`, and `boot.test.ts::clears_tab_windows_when_the_signed_in_session_is_missing`.
- [x] 42.2 Restore desktop geometry after temporary viewport clamps and across wide→narrow→wide changes; prove with failing tests `context.test.ts::desktop_geometry_returns_after_narrow_resize` and `persist.test.ts::viewport_clamp_does_not_replace_tab_geometry`.
- [x] 42.3 Adapt shared Admin/Settings navigation to the app window width while preserving its navigation landmark, current-page state and keyboard access; prove with failing browser tests `browser/admin-layout.test.ts::navigation_uses_full_window_width_when_narrow` and `browser/admin-layout.test.ts::navigation_stays_keyboard_accessible_when_narrow`.
- [x] 42.4 Run `make web-check`, `openspec validate`, and the project `verify` skill; record the exact tested commit in the PR.

## 43. Typed client in the web apps

Requires: client-architecture group 5 ("Typed API client")

Each task replaces hand-written response types and literal-path calls of one app with `createApiClient<paths>`, one PR per task. The existing tests of the app stay green unchanged. `ctx.api.fetch` stays for bytes, uploads and `/bff/*`.

- [x] 43.1 Shell (notifications, objects, households, desktop state, manifest, backup notice, launcher, opening a share link). Saving from a share link came with 43.6, whose operations it uses.
- [x] 43.2 Music.
- [x] 43.3 Photos. Uploads and the library import use Files and came with 43.6.
- [x] 43.4 Describe the success answers and request bodies that `server/openapi.json` leaves out (identity, storage, desktop state and manifest); prove with a failing test that every core operation answers a 2xx in the document.
- [x] 43.5 System apps, after 43.4. This also describes the search languages in discovery.
- [x] 43.6 Describe the Files operations the same way (the Files tests hold every request and answer against the document), then move Photos' uploads and library import and Files.
- [x] 43.7 Contacts, Tasks and Calendar.
- [x] 43.8 Ratchet for the web: a lint rule counts the hand-written API calls, and CI lets the count only go down; prove with rule tests and `scripts/tests/test_api_ratchet.py`.
- [x] 43.9 Ratchet for Dart: `scripts/check-api-ratchet.py` counts the hand-written API paths of packages and apps on both commits; prove with `scripts/tests/test_api_ratchet.py`.
- [x] 43.10 Turn the web rule into a plain ban: `eslint-suppressions.json` is gone, and `scripts/check-api-ratchet.py` refuses one that excuses a hand-written path.

## 44. Typed client in the native Apple apps

Requires: client-architecture group 43 ("Typed client in the web apps")

The Apple TV app writes its paths and response types by hand, so a change to the API shows only when a person opens the app.

- [x] 44.1 `StubeAPI`, a Swift package generated with the Dart client from the operations an app lists; prove with `swift_test.dart` in `stube_api_gen` and the package's own tests (`make swift-check`, CI job `swift`).
- [x] 44.2 The Apple TV app reads through it, its existing tests stay green, and `scripts/check-api-ratchet.py` refuses hand-written API paths in Swift apps.
