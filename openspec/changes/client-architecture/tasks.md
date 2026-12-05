# Tasks

Each group is one PR (< ~500 changed lines) and lands its own tests and docs. Every task names the failing test to write first. Rust tests use the Postgres harness from `stube-db`; web unit tests use Vitest (browser mode with Playwright for DOM, shadow-root and drag-and-drop behaviour); end-to-end tests use the Playwright harness of group 18. Commit scopes: `ui` (shell, system apps, components, tokens), `sdk` (`@stube/sdk`, Vite plugin, generated clients, `stube_tokens`), `server` and `core` (Rust), `ci`. Dependencies on MVP changes written in parallel are stated in plain text, not as `Requires:` lines (design.md, "Cross-change needs").

## 1. Web workspace and toolchain

- [ ] 1.1 Add `pnpm-workspace.yaml` (packages `web/*`, `web/packages/*`, `web/tools/*`, `server/crates/*/web`; `catalog:` with exact `svelte`, `vite`, `typescript`, `@sveltejs/vite-plugin-svelte`), root `package.json` (`packageManager`, `engines.node`), `.nvmrc`, strict `tsconfig.base.json`, ESLint (TypeScript and Svelte strict rules, plus a rule banning literal colours in shell and `@stube/ui` styles, and `eslint-comments/require-description` so every suppression states its reason) and Prettier; prove with failing test `web/packages/sdk/test/version.test.ts::exports_contract_version` and `web/tools/lint/test/no-literal-colour.test.ts::flags_hex_colour_in_style`.
- [ ] 1.2 Add `make web`, `make web-check` (frozen install, Prettier, ESLint, `svelte-check`, `tsc --noEmit`, Vitest) and add `web-check` to `make check`; add the CI `web` job with actions pinned to full commit SHAs; verify `make web-check` fails on a deliberately unformatted file and passes after `make fmt`.

## 2. Design tokens: source and generator

- [ ] 2.1 Add `design/tokens/base.tokens.json`, `semantic.light.tokens.json`, `semantic.dark.tokens.json`, `semantic.contrast-more.tokens.json` in the DTCG format with neutral placeholder values for every role in design D19, and the role list `design/tokens/roles.json`; build `web/tools/tokens` (Style Dictionary 4) with completeness and alias checks; prove with failing tests `web/tools/tokens/test/roles.test.ts::fails_on_missing_dark_role` and `fails_on_alias_cycle`.
- [ ] 2.2 Generate `web/packages/tokens/dist/tokens.css` (light under `:root`, dark under `[data-theme="dark"]` and the `prefers-color-scheme` query guarded by `:not([data-theme="light"])`, more-contrast under `[data-contrast="more"]` and `prefers-contrast: more`) and `tokens.ts`; prove with failing tests `css.test.ts::dark_query_skipped_when_light_forced`, `css.test.ts::contrast_more_selector_present`, `ts.test.ts::exports_every_role_per_theme`.
- [ ] 2.3 Generate the pure Dart package `clients/packages/stube_tokens` (ARGB `int` colours, `double` dimensions, `Duration`, cubic control points) and add it to the `clients/pubspec.yaml` workspace; prove with failing tests `web/tools/tokens/test/dart.test.ts::hex_becomes_argb_int` and `clients/packages/stube_tokens/test/tokens_test.dart::light_surface_base_matches_source`.
- [ ] 2.4 Add `design/tokens/contrast-pairs.json` and the WCAG contrast check, plus `make tokens` and `make tokens-check` (drift diff) in `make check`; prove with failing tests `contrast.test.ts::fails_text_pair_below_4_5`, `contrast.test.ts::fails_focus_ring_below_3`, and `make tokens-check` failing after editing a source without regenerating.

## 3. Icon registry

Requires: core-foundation group 16 ("Household modules: storage and service (`stube-sdk`, `stube-db`)")

- [ ] 3.1 Add `design/icons/*.svg` (initial set from design D19) and the icon checker (24×24 `viewBox`, `currentColor` only, no `<script>`, event attributes or external references); prove with failing tests `web/tools/tokens/test/icons.test.ts::rejects_script_element`, `rejects_onload_attribute`, `rejects_external_href`, `rejects_literal_fill`.
- [ ] 3.2 Generate the sprite and `IconName` type in `@stube/tokens`, `server/crates/stube-sdk/src/icons.rs` (`icons::NAMES`) and `stube_tokens/lib/src/icons.g.dart`; prove with failing tests `icons.test.ts::sprite_has_symbol_per_file`, `web/packages/tokens/test/icon-name.test-d.ts::unknown_name_is_type_error`, and Rust `icons::tests::names_sorted_and_unique`.
- [ ] 3.3 Amendment C4: the `ClientSurface` validator refuses a nav icon outside `icons::NAMES`; document the rule on `NavEntry` and `ObjectSummary.icon`; prove with failing test `contributions::tests::unknown_nav_icon_is_refused`.

## 4. `@stube/sdk`: contract and helpers

- [ ] 4.1 Add the contract types of design D3 (`ModuleBundle`, `MountHandle`, `ModuleContext`, `BackgroundContext`, `WindowHandle`, `Intent`, `ObjectRef`, `DragAndDrop`, `BackgroundControl`, `EventAccess`) and `CONTRACT_VERSION = "1.0.0"`; prove with failing type tests `web/packages/sdk/test/contract.test-d.ts::module_context_exposes_window_handle`, `background_context_has_no_window`, `on_before_close_accepts_async_guard`.
- [ ] 4.2 Add `isGlobalId`, `parseObjectPayload` and `serializeObjectPayload` (version 1, 1–1,000 items, ≤ 256 KiB, id/type agreement); prove with failing tests `payload.test.ts::round_trips`, `rejects_type_mismatch`, `rejects_more_than_1000_items`, `rejects_over_256_kib`, `rejects_unknown_version`.
- [ ] 4.3 Add client-route matching for `ClientSurface` patterns and `ProblemError` parsing of `application/problem+json`; prove with failing tests `routes.test.ts::fills_id_placeholder`, `routes.test.ts::matches_deep_link_to_module_route`, `problem.test.ts::keeps_type_title_status_detail_and_pointers`.
- [ ] 4.4 Add `@stube/sdk/testing` with `createTestContext` (records window, navigation, toast and drag-and-drop calls; serves API fixtures); prove with failing test `testing.test.ts::records_navigate_and_set_title`.
- [ ] 4.5 Add `stube_sdk::WEB_CONTRACT_VERSION` and a Rust test that reads the SDK's version source; prove with failing test `web_contract::tests::matches_sdk_package_version`. Assert the SDK build output has no framework import with failing test `build.test.ts::output_imports_no_framework`.

## 5. Typed API client

Requires: api-gateway group 13 ("OpenAPI document (scope `server`)"); api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [ ] 5.1 Generate `web/packages/sdk/src/generated/openapi.d.ts` with `openapi-typescript` from `server/openapi.json` in `make api-client`, and diff it in `make api-check`; prove with failing test `generated.test-d.ts::household_modules_path_is_typed` and `make api-check` failing when the generated file is stale.
- [ ] 5.2 Add `createApiClient<Paths>(api)` on `openapi-fetch` with middleware that sends through `ctx.api.fetch` and throws `ProblemError`; prove with failing tests `client.test.ts::validation_problem_becomes_problem_error_with_pointer`, `client.test.ts::forbidden_throws_without_parsing_data`.

## 6. `@stube/vite-plugin`

- [ ] 6.1 Library build of `src/index.ts` with content-hashed names, ES2022, Svelte `css: "external"`, and `dist/stube-bundle.json` (design D5 metadata and file list); prove with failing tests against fixture `web/packages/vite-plugin/test/fixtures/shared-module`: `plugin.test.ts::writes_bundle_metadata`, `plugin.test.ts::emits_component_css_as_file`.
- [ ] 6.2 Runtime modes and import allow-list: `shared` externalises the specifiers from `@stube/sdk/shared-specifiers.json` and records the resolved Svelte version; `bundled` externalises only `@stube/sdk`; refuse shell sources, `/assets/` and `/ui/` URLs and unmapped `svelte/*` subpaths; prove with failing tests `shared_mode_keeps_bare_svelte_imports`, `bundled_mode_externalises_only_sdk`, `rejects_shell_import`, `rejects_unmapped_svelte_subpath`, `fails_on_svelte_version_drift`.
- [ ] 6.3 Gzip budgets (default 60 KB) and the dev-server proxy to `STUBE_DEV_SERVER`; prove with failing tests `budget.test.ts::fails_over_budget_with_sizes`, `dev.test.ts::proxies_api_bff_and_ui`.
- [ ] 6.4 Add a "Web UI for a module" section to `.claude/skills/stube-ui/SKILL.md` (project layout `server/crates/stube-<module>/web/`, plugin options, runtime modes, budgets); verify the documented `pnpm --filter <module> build` command produces `stube-bundle.json` in the fixture.

## 7. `WebBundle` contribution and `stube-web-embed`

Requires: core-foundation group 4 ("Manifest and registry (`stube-sdk`)"); core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)")

- [ ] 7.1 Add `WebBundle`, `WebFile`, `WebBundleMeta`, `Runtime`, `WindowDefaults`, `BackgroundDecl` to `stube-sdk` (`#[non_exhaustive]`, const constructors, docs; module contract minor bump recorded in the changelog); prove with failing tests `web::tests::bundle_key_is_module_id` and `contributions::tests::second_web_bundle_is_refused`.
- [ ] 7.2 Create helper crate `server/crates/stube-web-embed` (`kind = "helper"`) with the proc macro `bundle!("web/dist")` and `track()` for `build.rs`; prove with failing tests `tests/embed.rs::embeds_every_listed_file`, `tests/embed.rs::missing_dist_yields_unbuilt_bundle` and trybuild compile-fail case `ui/missing_dist_required.rs` (with `STUBE_WEB_REQUIRED=1`).
- [ ] 7.3 Amendment C1: reserve module ids `web` and `system`; prove with failing test `registry::tests::web_and_system_ids_are_reserved`.
- [ ] 7.4 Update `.claude/skills/stube-module/SKILL.md` (contribution table row `WebBundle`, the `web/` project, `build.rs`) and `.claude/skills/stube-core-extension/SKILL.md` (web contract versioning next to the Rust contract); verify the architecture check passes for a module crate that depends on `stube-web-embed`.

## 8. `stube-web`: crate, configuration and shell serving

Requires: core-foundation group 3 ("Configuration (`stube`)"); core-foundation group 11 ("Server startup and readiness (`stube`)"); core-foundation group 12 ("Module lifecycle in the server (`stube`)")

- [ ] 8.1 Create `server/crates/stube-web` (`kind = "core"`) registering `[web]` (`dev_origins`); prove with failing tests `config::tests::dev_origins_refused_for_non_loopback_public_url` and `config::tests::unknown_web_key_fails_startup`.
- [ ] 8.2 Embed `web/shell/dist` and serve `GET /`, `GET /app/{*path}` and `/assets/{file}` with the design D2 headers; compute the import-map hash at startup; prove with failing tests `serve::tests::index_csp_contains_import_map_hash`, `serve::tests::app_paths_serve_index_with_no_cache`, `serve::tests::assets_are_immutable_and_nosniff`, `serve::tests::index_has_coop_and_referrer_policy`.
- [ ] 8.3 Merge `Web::router()` in the `stube` binary; prove with failing test `tests/app.rs::shell_served_at_root_without_auth`.

## 9. `stube-web`: bundle serving and validation

Requires: core-foundation group 5 ("Contributions registry and core pseudo-module (`stube-sdk`, `stube`)")

- [ ] 9.1 Register the `WebBundle` validator (design D5 rules); prove with failing tests `validator::tests::refuses_contract_mismatch`, `refuses_svelte_mismatch_naming_both_versions`, `refuses_path_escape`, `refuses_missing_entry`, `refuses_foreign_module_id`, `refuses_unknown_background_slot`, `unbuilt_bundle_only_warns`.
- [ ] 9.2 Serve `/ui/modules/{id}/{file}` with the content-type allow-list and immutable caching, 404 for unknown files and instance-disabled modules; prove with failing tests `bundles::tests::entry_is_text_javascript_immutable`, `unknown_file_is_404`, `instance_disabled_module_is_404`.
- [ ] 9.3 Serve `/manifest.webmanifest` and `/sw.js` from the shell build; prove with failing tests `pwa::tests::manifest_scope_and_start_url_are_root`, `pwa::tests::service_worker_is_no_cache`.

## 10. UI manifest endpoint

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)"); api-gateway group 7 ("stube-gateway: household binding and module enablement (scope `server`)"); identity group 14 ("Token verifier, revocation, introspection"); mcp-host group 6 ("Core tools and parity harness")

- [ ] 10.1 `GET /api/v1/ui/manifest` (`RouteSpec`, `core:read`, `User` only) with build id, modules, surfaces, bundles, `authorized`, `system_apps` by role and flag, and features from discovery; prove with failing tests `tests/ui_manifest.rs::member_sees_enabled_modules_with_bundles`, `owner_gets_admin_system_app`, `missing_module_scope_marks_unauthorized`, `unbuilt_bundle_listed_with_reason`, `link_principal_is_forbidden`, `instance_admin_token_is_household_required`, `unauthenticated_is_401`.
- [ ] 10.2 `ETag`, `Cache-Control: private, no-cache` and 304; prove with failing test `tests/ui_manifest.rs::matching_if_none_match_is_304`.
- [ ] 10.3 REST-only check; prove with failing test `tests/parity.rs::no_ui_tools_and_module_list_matches_core_list_modules`.

## 11. Desktop state

Requires: api-gateway group 10 ("Idempotency layer, sealing and sweeper (scope `server`)"); jobs-and-events group 13 ("Router and delivery lanes"); identity group 27 ("Household, membership and token events")

- [ ] 11.1 Migration `core/web` 1 (`core.web_desktops`) and the state JSON Schema; prove with failing tests `migrations::tests::web_desktops_is_tenant_isolated`, `desktop::tests::rejects_25_windows_with_pointer`, `desktop::tests::rejects_route_over_2048_chars`.
- [ ] 11.2 `GET` and `PUT /api/v1/ui/desktop` (`Replay`, 64 KiB limit, `If-Match`); prove with failing tests `tests/desktop.rs::default_state_without_row`, `put_then_get_round_trips_with_etag`, `stale_if_match_is_412`, `oversized_body_is_413`, `retry_with_same_key_replays`, `reused_key_other_body_is_422`, `link_principal_is_forbidden`, `instance_admin_token_is_household_required`, `missing_write_scope_is_forbidden`, `households_are_isolated`.
- [ ] 11.3 Subscribers for `dev.stube.core.household.deleted` and `dev.stube.core.membership.removed`; prove with failing tests `purge::tests::household_deleted_removes_its_rows`, `purge::tests::membership_removed_removes_account_row`.

## 12. Identity amendments for the web client

Requires: identity group 6 ("Sessions and login pages"); identity group 10 ("Client registry and dynamic registration"); identity group 13 ("Token endpoint: code, refresh, ID token"); identity group 17 ("Token exchange and service accounts"); identity group 21 ("`/api/v1/me` endpoints")

- [ ] 12.1 Amendment I1: preregister `stube-web` (first-party, confidential, in-process authentication, redirect `<public_url>/bff/callback`, not deletable); prove with failing tests `oauth::tests::stube_web_shows_continue_as_page`, `stube_web_code_rejected_on_http_token_endpoint`, `stube_web_rejected_on_revoke_and_introspect`, `stube_web_cannot_be_deleted`.
- [ ] 12.2 Amendment I2: `WebTokenService` (`exchange_code`, `refresh`, `switch_household`, `revoke`) sharing the grant code paths; prove with failing tests `web_token_service::tests::code_exchange_matches_http_grant_claims`, `refresh_reuse_revokes_family`, `switch_household_requires_membership`, `revoke_emits_token_revoked`.
- [ ] 12.3 Amendment I3: scope narrowing for `stube-web`; prove with failing tests `scopes::tests::stube_web_member_gets_no_core_admin`, `stube_web_drops_disabled_module_scope`, `other_clients_still_get_invalid_scope`.
- [ ] 12.4 Amendments I4 and I5: `/me/sessions` lists the `stube-web` grant and deleting it revokes the family; `Identity::end_browser_session`; prove with failing tests `tests/me_sessions.rs::web_grant_listed_and_deletable`, `sessions::tests::end_browser_session_deletes_row`.

## 13. BFF sign-in

Requires: core-foundation group 10 ("Sealing (`stube-sdk`, `stube-db`)"); identity group 12 ("Authorization endpoint, prompt and consent"); client-architecture group 12 ("Identity amendments for the web client")

- [ ] 13.1 Migration `core/web` 2 (`core.web_sessions`, instance scope only); prove with failing test `migrations::tests::web_sessions_invisible_to_household_tx`.
- [ ] 13.2 `GET /bff/login` (return-target validation, sealed Lax flow cookie, at most 3, scopes and `max_age` per purpose, PKCE S256); prove with failing tests `bff::tests::return_to_rejects_protocol_relative_and_backslash`, `flow_cookie_is_sealed_host_prefixed_lax`, `fourth_flow_drops_oldest`, `admin_purpose_requests_instance_admin_with_max_age_0`.
- [ ] 13.3 `GET /bff/callback` (state match, code exchange, nonce, session row, Strict cookie, redirect and popup pages, generic and no-household error pages); prove with failing tests `tests/bff_login.rs::passkey_login_sets_strict_cookie_and_redirects`, `state_without_flow_cookie_creates_no_session`, `reused_callback_creates_no_session`, `account_without_household_sees_reason`, `responses_never_contain_tokens`.
- [ ] 13.4 `GET /bff/session`; prove with failing tests `tests/bff_login.rs::session_returns_csrf_token`, `session_without_cookie_is_401_problem`.

## 14. Gateway: web-session authentication and CSRF

Requires: api-gateway group 6 ("stube-gateway: authentication and scopes (scope `server`)"); client-architecture group 13 ("BFF sign-in")

- [ ] 14.1 Amendment A1: `AuthMethods::WebSession` (REST default, refused on protocol routes), `WebSessionAuthenticator` with `DenyAll`, cookie resolution in `Authenticate` with the `Sec-Fetch-Site` rule; prove with failing tests `authn::tests::cookie_used_without_authorization_header`, `bearer_wins_over_cookie`, `protocol_routes_ignore_cookie`, `cross_site_fetch_ignores_cookie`, `fetch_site_none_only_for_safe_methods`, `startup_refuses_web_session_on_protocol_spec`.
- [ ] 14.2 Amendment A2: CSRF layer answering `urn:stube:problem:web:csrf-failed`; prove with failing tests `csrf::tests::missing_header_is_403_csrf_failed`, `wrong_origin_without_fetch_metadata_is_403`, `valid_token_passes`, `bearer_requests_skip_csrf`.
- [ ] 14.3 `stube-web` implements the authenticator (cached access token, admin family for `/api/v1/admin/`, idle expiry, throttled `last_seen_at`) and registers it; prove with failing tests `tests/bff_api.rs::cookie_request_has_stube_web_principal`, `admin_path_uses_admin_family`, `expired_session_is_401_and_row_deleted`, `mcp_ignores_cookie`.

## 15. BFF refresh, switching, step-up and sign-out

Requires: client-architecture group 14 ("Gateway: web-session authentication and CSRF")

- [ ] 15.1 Serialised refresh (row lock plus single-flight, store before use); prove with failing tests `refresh::tests::burst_of_20_refreshes_once`, `refresh::tests::invalid_grant_deletes_session`.
- [ ] 15.2 `POST /bff/household`; prove with failing tests `tests/bff_switch.rs::switch_to_member_household`, `foreign_household_is_404_and_binding_kept`, `retry_does_not_exchange_twice`, `missing_csrf_is_403`.
- [ ] 15.3 `step_up`, `scope` and `admin` purposes in the callback; prove with failing tests `tests/bff_login.rs::step_up_replaces_family_and_revokes_old`, `admin_family_stored_beside_household_family`, `non_admin_admin_family_gets_403_on_admin_api`.
- [ ] 15.4 `POST /bff/logout` and the hourly expiry sweeper; prove with failing tests `tests/bff_logout.rs::logout_revokes_families_and_ends_login_session`, `retried_logout_is_204`, `sweeper::tests::deletes_idle_and_absolute_expired`, `tests/bff_api.rs::revoked_grant_signs_browser_out_within_30s`.

## 16. Shell skeleton, boot and module loader

Requires: client-architecture group 10 ("UI manifest endpoint"); client-architecture group 14 ("Gateway: web-session authentication and CSRF")

- [ ] 16.1 Create `web/shell` (Svelte 5, Vite) with the import map generated from Svelte's `exports`, `shared-specifiers.json` for `@stube/sdk`, the unsupported-browser page and an 80 KB initial budget; prove with failing tests `web/shell/test/importmap.test.ts::maps_every_svelte_export`, `writes_shared_specifiers_with_svelte_version`, `budget.test.ts::initial_load_within_80kb`.
- [ ] 16.2 Boot: `/bff/session`, manifest, redirect to `/bff/login?return_to=<deep link>` on 401; prove with failing tests `boot.test.ts::redirects_to_login_with_return_to_on_401`, `boot.test.ts::loads_manifest_after_session`.
- [ ] 16.3 Module loader: contract and runtime checks, one import per bundle, shadow-root host with bundle CSS, error panel, 5 s unmount timeout; prove with failing browser tests `loader.test.ts::imports_bundle_once_for_two_windows`, `mount_throw_shows_error_panel_only_in_its_window`, `refuses_contract_mismatch`, `module_css_does_not_leak_into_dock`, `slow_unmount_times_out`.

## 17. Shell implementation of `ModuleContext`

- [ ] 17.1 `ctx.api.fetch` (same-origin, CSRF header, `Idempotency-Key` on unsafe methods, two retries with the same key) and step-up, admin and scope handling with the popup and `BroadcastChannel("stube-bff")`; prove with failing tests `api.test.ts::same_key_on_retry`, `csrf_header_only_on_unsafe_methods`, `step_up_problem_opens_dialog_then_retries_once`, `popup_blocked_falls_back_to_redirect_after_save`.
- [ ] 17.2 Route, `navigate`, `onRouteChange`, window handle wiring (title, badge, close guard), `toast`, `signal`; prove with failing tests `context.test.ts::navigate_updates_route_and_deep_link`, `close_guard_false_keeps_window`, `signal_aborts_after_unmount`.
- [ ] 17.3 `ctx.objects.open` (resolve, deep link, `open_with` by MIME specificity, not-found toast) and `openModule`; prove with failing tests `objects.test.ts::open_with_prefers_specific_mime`, `invisible_object_toasts_not_found`, `single_window_module_is_focused`.

## 18. End-to-end harness and fixture modules

Requires: client-architecture group 16 ("Shell skeleton, boot and module loader")

- [ ] 18.1 Add `server/crates/stube-e2e-modules` (`kind = "module"`, behind the `e2e` feature, never in release builds) with modules `alpha` and `beta` whose web UIs offer drag sources, drop targets, a multi-window flag and a `mini-player` background surface; prove with failing test `tests/e2e_modules.rs::release_profile_excludes_e2e_modules`.
- [ ] 18.2 Add `web/e2e` (Playwright, Chromium, Firefox, WebKit) starting a throwaway server like the `verify` skill (temporary Postgres, free port, test accounts, cleanup on failure) and the CI `e2e` job; prove with failing test `e2e/signin.spec.ts::passkey_sign_in_reaches_desktop` (virtual authenticator).

## 19. Window manager

- [ ] 19.1 Pure state machine in `web/shell/src/wm/`: cascade placement, MRU focus, move clamping, minimum size, snap zones and restore, maximise, minimise, multi-window rules, 24-window limit, viewport re-clamp; prove with failing tests `wm.test.ts::cascades_by_32px`, `focus_raises_and_records_mru`, `title_bar_stays_reachable`, `resize_stops_at_min_size`, `snap_left_fills_half`, `moving_snapped_restores_size`, `maximise_excludes_dock_and_mini_player`, `single_window_app_focuses_existing`, `twenty_fifth_window_refused`, `viewport_shrink_reclamps`.
- [ ] 19.2 Window frame components (title bar, eight resize handles, snap preview, error panel) bound to the state machine; prove with failing browser tests `window.test.ts::title_bar_double_click_toggles_maximise`, `corner_drag_resizes`, and e2e `e2e/windows.spec.ts::snap_left_by_drag`.

## 20. Dock, launcher apps and account menu

Requires: identity group 21 ("`/api/v1/me` endpoints")

- [ ] 20.1 Dock (pinned, running, badges, multi-window popover, `Mod`/middle click for a new window, position preference); prove with failing tests `dock.test.ts::running_unpinned_app_appears_until_closed`, `badge_sums_per_app`, `mod_click_opens_second_window`, `several_windows_list_on_click`.
- [ ] 20.2 Launcher apps section (filter, Enter opens or focuses, Admin only when listed) and the account menu (households from `/api/v1/me/households`, switch through `POST /bff/household` then reload, sign out); prove with failing tests `launcher.test.ts::filters_apps_by_substring`, `admin_hidden_for_member_manifest`, `account-menu.test.ts::switch_posts_household_then_reloads`.

## 21. Desktop persistence, deep links and update detection

Requires: client-architecture group 11 ("Desktop state")

- [ ] 21.1 Save 2 s after changes and on hide with `keepalive`; restore, dropping apps missing from the manifest and re-clamping; prove with failing tests `persist.test.ts::debounces_saves_by_2s`, `saves_on_visibility_hidden_with_keepalive`, `restore_drops_unknown_apps`, and e2e `e2e/desktop.spec.ts::layout_survives_reload`.
- [ ] 21.2 URL sync with `replaceState`, deep-link opening, notice for apps not in the household; prove with failing tests `deeplink.test.ts::opens_module_route_from_app_path`, `unavailable_app_shows_notice`.
- [ ] 21.3 Manifest refresh rules and the "Stube was updated" notice; "turned off" state for removed modules; prove with failing tests `updates.test.ts::changed_build_shows_reload_notice_without_reloading`, `removed_module_marks_windows_turned_off`.

## 22. Shared event stream

Requires: jobs-and-events group 16 ("SSE stream basics"); jobs-and-events group 18 ("SSE resume, reset and CloudEvents")

- [ ] 22.1 Leader election with Web Locks, relay over `BroadcastChannel("stube-events")`, takeover with the last id, per-tab fallback, `ctx.events.subscribe`, resync on `reset`; prove with failing tests `events.test.ts::one_stream_for_three_tabs`, `takeover_sends_last_event_id`, `falls_back_without_web_locks`, `reset_tells_subscribers_to_resync`.

## 23. Keyboard model and accessibility

- [ ] 23.1 Shell shortcuts with text-field exemptions, window menu with keyboard move and resize, the shortcut overview; prove with failing tests `keys.test.ts::alt_backtick_cycles_mru`, `shortcuts_ignored_in_text_field_except_mod_k_and_escape`, `window_menu_moves_10px_per_arrow`, and e2e `e2e/keyboard.spec.ts::every_listed_shortcut_works`.
- [ ] 23.2 F6 regions without focus traps, focus restore, live-region announcements, `inert` minimised windows, reduced-motion and contrast attributes from preferences and media queries; prove with failing tests `a11y.test.ts::f6_cycles_regions`, `tab_leaves_window_at_last_control`, `closing_last_window_focuses_dock`, `announces_window_open`, `minimised_window_is_inert`, `reduced_motion_disables_animation`, and e2e `e2e/axe.spec.ts::desktop_launcher_and_tray_have_no_violations`.

## 24. Drag and drop and Send to

Requires: client-architecture group 18 ("End-to-end harness and fixture modules")

- [ ] 24.1 `ctx.dnd.draggable` and `dropTarget` with type-filtered highlighting, payload validation, `text/uri-list` and `text/plain`; prove with failing browser tests `dnd.test.ts::forged_payload_not_delivered`, `unaccepted_type_not_highlighted`, `sets_uri_list_and_plain_text`, and e2e `e2e/dnd.spec.ts::alpha_item_dropped_on_beta_target`.
- [ ] 24.2 "Send to…" dialog (`ctx.dnd.offer`, `Mod+Shift+S`) and OS-file drops on the desktop with share-target choice and navigation prevention; prove with failing tests `send-to.test.ts::lists_only_targets_accepting_every_item`, `no_target_message`, `desktop-drop.test.ts::opens_share_intent_with_files`, `drop_outside_target_does_not_navigate`.

## 25. Background surfaces and mini-player host

Requires: client-architecture group 18 ("End-to-end harness and fixture modules")

- [ ] 25.1 `ctx.background.start/stop/running`, `surface.onInput`, slot replacement, undeclared-surface failure, host region in the dock and above the compact bottom bar; prove with failing tests `background.test.ts::start_twice_delivers_input_without_remount`, `other_module_replaces_surface`, `undeclared_surface_rejects`, and e2e `e2e/mini-player.spec.ts::surface_survives_closing_last_window`.

## 26. Compact mode

- [ ] 26.1 Breakpoint switching, fullscreen presentation, bottom bar with launcher, switcher, tray and account menu, history-based back, no desktop save, transitions both ways, 44 px targets; prove with failing tests `compact.test.ts::only_one_app_visible`, `back_returns_to_previous_screen`, `does_not_save_desktop`, `growing_viewport_turns_apps_into_windows_without_remount`, and e2e `e2e/compact.spec.ts::phone_390x844_flow`.

## 27. `@stube/ui`: controls and feedback

- [ ] 27.1 `Button`, `IconButton` (required `label`), `Switch`, `Checkbox`, `RadioGroup`, `TextField` (description and error wiring, problem pointers), `Select`; prove with failing tests per component (`<name>.test.ts::keyboard_and_roles`, `<name>.test.ts::axe_clean`) and `icon-button.test-d.ts::label_is_required`.
- [ ] 27.2 `ProgressBar`, `Spinner`, `EmptyState`, `ProblemView` (by problem `type`); prove with failing tests `problem-view.test.ts::chooses_actions_by_type_not_status`, `problem-view.test.ts::axe_clean`.

## 28. `@stube/ui`: overlays, collections and forms

- [ ] 28.1 `MenuButton`/`Menu`, `Dialog`, `Popover`, `Tooltip`, `Tabs`, `Toolbar` using `popover` and `<dialog>`; prove with failing tests `menu.test.ts::enter_opens_arrow_moves_escape_returns_focus`, `dialog.test.ts::traps_focus_and_restores`, `toolbar.test.ts::roving_tabindex`, each with `axe_clean`.
- [ ] 28.2 Virtualised `ListView` and `GridView` with selection, type-ahead and drag-source support, `Breadcrumbs`; prove with failing tests `list-view.test.ts::shift_arrow_extends_selection_and_announces`, `type_ahead_moves_focus`, `renders_only_visible_rows`.
- [ ] 28.3 `SchemaForm` (design D21 subset, merge patch of changed keys, pointer errors, read-only fallback); prove with failing tests `schema-form.test.ts::sends_only_changed_keys`, `maps_validation_pointer_to_field`, `one_of_property_is_read_only_json`, `read_only_mode_sends_nothing`.
- [ ] 28.4 Add the shared components, token roles and accessibility checklist to `.claude/skills/stube-ui/SKILL.md`; verify every component named there exists in `@stube/ui`.

## 29. Core amendments for settings schemas and deep links

Requires: core-foundation group 19 ("Object resolution (`stube-sdk`, `stube`)"); core-foundation group 20 ("Settings (`stube-sdk`, `stube-db`, `stube`)")

- [ ] 29.1 Amendment C2: `include=schema` on `GET /api/v1/settings/{module}` and `include_schema` on `core_get_settings`; prove with failing tests `tests/settings_api.rs::include_schema_returns_compiled_schemas`, `include_schema_link_principal_is_forbidden`, `include_schema_module_off_is_404`, `tests/parity.rs::core_get_settings_with_schema_matches_rest`.
- [ ] 29.2 Amendment C3: deep-link format and `stube_sdk::testing::assert_deep_links_match_surface`; prove with failing tests `testing::tests::deep_link_outside_surface_routes_fails`, `testing::tests::deep_link_with_other_module_prefix_fails`.

## 30. Settings app

Requires: identity group 15 ("Personal access tokens and app passwords"); identity group 21 ("`/api/v1/me` endpoints"); core-foundation group 21 ("Exports (`stube-sdk`, `stube-db`, `stube`)"); client-architecture group 29 ("Core amendments for settings schemas and deep links")

- [ ] 30.1 Profile, Security (passkeys with WebAuthn, password with TOTP, recovery codes, linked identities), Sessions and devices (current one marked); prove with failing tests `settings/security.test.ts::passkey_registration_needs_step_up_then_succeeds`, `settings/sessions.test.ts::marks_current_and_ends_other`, and e2e `e2e/settings.spec.ts::end_other_session_signs_it_out`.
- [ ] 30.2 App passwords and tokens (shown once, protocol URLs from discovery), Households (switch, leave, create when allowed), My data (export, delete account); prove with failing tests `settings/app-passwords.test.ts::secret_shown_once_with_music_url`, `settings/households.test.ts::leave_calls_delete_own_membership`, and e2e `e2e/settings.spec.ts::app_password_after_step_up_keeps_windows`.
- [ ] 30.3 Appearance (theme, contrast, motion, dock position into desktop `preferences`), Notifications toggle placeholder (hidden without `features.web_push`), Apps (module settings through `SchemaForm`, household read-only without manage); prove with failing tests `settings/appearance.test.ts::dark_theme_applies_and_persists`, `settings/apps.test.ts::member_household_section_read_only`, `settings/apps.test.ts::forbidden_patch_shows_problem_title`, and e2e `e2e/axe.spec.ts::settings_views_have_no_violations`.

## 31. Admin app: household

Requires: core-foundation group 17 ("Household modules: REST and MCP (`stube`)"); core-foundation group 18 ("Module data purge (`stube`)"); identity group 22 ("`/api/v1/household`: household, members, invitations"); identity group 23 ("`/api/v1/household`: join rules, service accounts, recovery audit"); blob-storage group 14 ("Quotas, usage API and MCP tool"); search-and-activity group 11 ("Reindex")

- [ ] 31.1 Overview, Members (roles, removal), Invitations (link with copy, pending list, revoke); prove with failing tests `admin/members.test.ts::admin_cannot_offer_owner_role`, `admin/invitations.test.ts::shows_url_once_and_lists_pending`, `admin/invitations.test.ts::retry_reuses_idempotency_key`, and e2e `e2e/admin.spec.ts::member_deep_link_shows_forbidden`.
- [ ] 31.2 Apps on and off, purge with typed confirmation, Storage quotas and usage, Search language and reindex, join rules, recovery audit, household export and deletion; prove with failing tests `admin/apps.test.ts::purge_sent_only_after_typed_name`, `admin/storage.test.ts::quota_shown_next_to_usage`, `admin/search.test.ts::reindex_in_progress_problem_shown`, and e2e `e2e/axe.spec.ts::admin_household_views_have_no_violations`.

## 32. Instance storage overview and Admin app: instance

Requires: api-gateway group 11 ("Sealed cursors (scope `server`)"); identity group 24 ("`/api/v1/admin` instance administration"); blob-storage group 14 ("Quotas, usage API and MCP tool")

- [ ] 32.1 Amendment B1: `GET /api/v1/admin/storage`; prove with failing tests `tests/admin_storage.rs::instance_admin_lists_households_with_quota_and_usage`, `household_token_is_forbidden`, `cursor_pages_without_duplicates`.
- [ ] 32.2 Instance views (accounts, households with quota and usage, identity providers, join-rule approvals, clients) using the admin family; prove with failing tests `admin/instance.test.ts::no_member_identities_in_household_view`, `admin/instance.test.ts::owner_without_flag_sees_forbidden_title`, and e2e `e2e/admin.spec.ts::household_quota_after_admin_popup`.

## 33. Invitations by email

Requires: identity group 22 ("`/api/v1/household`: household, members, invitations")

Depends on `notifications-and-outbound` for the `mail` provider (design.md, Cross-change needs); tests use a fake `mail` provider until it lands.

- [ ] 33.1 Amendment I6: optional `email` on `POST /api/v1/household/invitations`; prove with failing tests `tests/invitations.rs::email_invitation_sends_one_mail`, `retry_with_same_key_sends_no_second_mail`, `without_mail_is_409_and_creates_nothing`, `member_with_email_is_403_and_sends_nothing`.
- [ ] 33.2 Email field in the Admin invitation form when mail is available; prove with failing test `admin/invitations.test.ts::email_field_hidden_without_mail`.

## 34. Search app and launcher results

Requires: search-and-activity group 10 ("Search REST, MCP and discovery")

- [ ] 34.1 Launcher Results section (two-character minimum, 200 ms debounce, abort, eight results, plain-text snippets, problem title on failure); prove with failing tests `launcher-search.test.ts::one_request_after_fast_typing`, `aborts_previous_request`, `snippet_markup_rendered_as_text`, `rate_limited_problem_keeps_apps_working`.
- [ ] 34.2 Search app (query, type and facet filters, time range, mode when semantic spaces exist, cursor paging without duplicates, URL state, draggable results); prove with failing tests `search-app.test.ts::filter_by_type_updates_url`, `next_page_appends_without_duplicates`, `semantic_mode_hidden_without_spaces`, and e2e `e2e/search.spec.ts::bob_does_not_find_alices_private_file`.

## 35. Notifications tray and Web Push

Depends on `notifications-and-outbound` for the in-app notification API, its `StateChange` collection, push subscription endpoints and the VAPID key (design.md, Cross-change needs); until it lands the tray stays hidden behind `features.notifications`.

- [ ] 35.1 Tray (unread count, list, mark read, mark all, open object, toast on new unread), hidden without the feature; prove with failing tests `tray.test.ts::new_notification_increments_count_and_toasts`, `open_marks_read_and_opens_deep_link`, `hidden_without_feature`.
- [ ] 35.2 Service worker push and click handling (same-origin `/app/` only) and the Settings toggle that asks for permission only on click; prove with failing tests `sw.test.ts::foreign_link_opens_root`, `sw.test.ts::focuses_existing_tab`, `settings/notifications.test.ts::no_permission_prompt_without_click`.

## 36. OpenAPI document and generated clients

Requires: api-gateway group 17 ("Client generation, stube_core switch, CI (scopes `sdk`, `ci`)")

- [ ] 36.1 Regenerate the Dart client and the TypeScript types for the endpoints of groups 10, 11, 29, 32 and 33, and update `stube_core` callers if any; verify `make api-check` and `dart test` in `clients/packages/stube_core` pass.

## 37. Verify skill and integration

- [ ] 37.1 Extend `.claude/skills/verify/SKILL.md`: check `GET /` (CSP with import-map hash), `/ui/modules/<id>/<entry>` from the manifest, `GET /api/v1/ui/manifest` with a `stube admin token`, and `GET /bff/session` answering 401 without a cookie; verify by running the skill against a throwaway server.
- [ ] 37.2 Run `make check` (including `web-check`, `tokens-check` and `api-check`), the Playwright suite and the project `verify` skill; all pass.
