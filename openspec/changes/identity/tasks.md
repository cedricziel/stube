# Tasks

Each numbered group is one PR (< ~500 changed lines). Write the named test first and watch it fail. Test paths are relative to `server/crates/stube-identity/`; database tests use `stube_db::testing::TestDb`. This change is third in the implementation order, after `core-foundation` and `api-gateway`; groups 1–21 need only those. Groups that need a later change carry a `Requires:` line (design.md Decision 11). Migrations are forward-only; there are no down migrations.

## 1. Crate scaffold, configuration and opaque tokens

- [x] 1.1 Add `stube-identity` to the workspace with the `Identity` skeleton and the `[identity]` config section (`household_creation`, `household_purge_after_days`) registered with the config registry; prove with `config::tests::household_creation_defaults_to_admins` and `stube` test `config::tests::unknown_identity_key_fails_startup` (the registry lives in the `stube` binary crate)
- [x] 1.2 Opaque token generation and hashing for `stube_rt_`, `stube_pat_`, `stube_app_`, `stube_cs_` with constant-time verify; prove with `crypto::tests::token_has_prefix_and_256_bits` and `crypto::tests::hash_lookup_rejects_one_bit_change`

## 2. Accounts, household settings and memberships storage

- [x] 2.1 Migration `0001_accounts` (accounts, household_settings, memberships, join_blocks, invitations, recovery_audit) declared through `core.enable_instance_scope` and, for memberships, join_blocks and invitations, `core.enable_tenant_isolation`; prove with `tests/rls.rs::household_tx_sees_only_own_memberships` and `tests/rls.rs::household_tx_cannot_read_accounts`
- [x] 2.2 Account and household service: create household through `Households::create` with creator as owner, username uniqueness; prove with `tests/accounts.rs::creator_becomes_owner` and `tests/accounts.rs::duplicate_username_conflicts`
- [x] 2.3 Invariants: last owner, last active instance admin (flag, disable, delete), under concurrency (the last-sign-in-method invariant lands with credential deletion in 5.4 and 21.2, once credential tables exist); prove with `tests/accounts.rs::last_owner_cannot_be_demoted_concurrently`, `tests/accounts.rs::last_instance_admin_cannot_disable_self` and `tests/accounts.rs::admin_cannot_grant_admin`
- [x] 2.4 Leaving or removal writes a `join_blocks` row (`left`/`removed`); prove with `tests/accounts.rs::leaving_creates_join_block`

## 3. Password, TOTP and recovery codes

- [x] 3.1 Migration `0002_credentials` (password_credentials, recovery_codes, one_time_links); Argon2id with dummy-hash timing for unknown users; TOTP secret sealed with `Sealer`; prove with `tests/password.rs::unknown_user_still_hashes` and `tests/password.rs::totp_secret_is_sealed_at_rest`
- [x] 3.2 TOTP enrol/verify with ±1 step and replay rejection; prove with `authn::totp::tests::same_step_code_rejected_twice` and `authn::totp::tests::two_steps_drift_rejected`
- [x] 3.3 Password rules (12–128 chars, TOTP mandatory); prove with `tests/password.rs::password_without_totp_rejected`
- [x] 3.4 Recovery codes: 10 × 12 Crockford base32 chars, replace previous set, single use; prove with `tests/recovery.rs::code_consumed_once`, `tests/recovery.rs::regeneration_invalidates_old_set` and `authn::recovery::tests::code_has_60_bits`
- [x] 3.5 Store recovery codes as `DerivedKey::mac` tags (`identity/recovery-code/v1`, context = account ID) in `code_mac`, verify by scanning the account's unused rows with `verify_mac`; prove with failing tests `tests/recovery.rs::stored_value_is_keyed_mac_not_sha256`, `tests/recovery.rs::code_verifies_after_master_key_rotation` and `tests/recovery.rs::other_accounts_code_rejected`

## 4. Throttling and client IP

- [x] 4.1 Migration `0003_rate_limits` and fixed-window limiter keyed by submitted username and IP; prove with `tests/throttle.rs::sixth_username_failure_is_rate_limited`, `tests/throttle.rs::unknown_username_limited_identically` and `tests/throttle.rs::window_expiry_resets`
- [x] 4.2 Passkey failures count only per IP; prove with `tests/throttle.rs::password_throttle_does_not_block_passkey`
- [x] 4.3 Client IP from peer, forwarded headers only from `server.trusted_proxies`; 429 as `urn:stube:problem:rate-limited` with `Retry-After`; prove with `authn::ip::tests::forwarded_header_ignored_from_untrusted_peer` and `tests/throttle.rs::rate_limited_problem_has_retry_after`
- [x] 4.4 `authn::ip::client_ip` takes the right-most `Forwarded`/`X-Forwarded-For` hop not in `trusted_proxies` (RFC 7239), left-most when all are trusted, TCP peer on an unparseable hop, using the gateway's test vectors; prove with failing tests `authn::ip::tests::rightmost_untrusted_xff_hop_wins`, `authn::ip::tests::forwarded_header_skips_trusted_hops`, `authn::ip::tests::obfuscated_hop_falls_back_to_peer` and `tests/throttle.rs::forged_xff_prefix_does_not_reset_login_ip_bucket`

## 5. Passkeys

- [x] 5.1 Add `webauthn-rs` with state serialisation; migration `0004_passkeys` (passkeys, webauthn_ceremonies); registration with RP ID from `public_url`; prove with `tests/passkeys.rs::registration_round_trip_with_soft_authenticator`
- [x] 5.2 Discoverable authentication with user verification required; prove with `tests/passkeys.rs::usernameless_login_resolves_account` and `tests/passkeys.rs::deleted_credential_fails_generically`
- [x] 5.3 Counter regression flags `possibly_cloned` and fails; prove with `tests/passkeys.rs::counter_regression_flags_clone`
- [x] 5.4 A `possibly_cloned` passkey rejects every later assertion, a counter-0 authenticator stays exempt, and a flagged passkey can be deleted even as the last credential (WebAuthn L3 §6.1.1); prove with failing tests `tests/passkeys.rs::flagged_passkey_rejects_higher_counter`, `tests/passkeys.rs::zero_counter_passkey_not_flagged`, `tests/passkeys.rs::flagged_last_passkey_can_be_deleted` and `tests/passkeys.rs::foreign_flagged_passkey_delete_is_404`

## 6. Sessions and login pages

- [x] 6.1 Migration `0005_sessions`; session create/lookup by hash, 7 d idle / 30 d absolute, `__Host-` cookie attributes; prove with `tests/sessions.rs::idle_session_expires` and `tests/sessions.rs::cookie_attributes_are_strict`
- [x] 6.2 askama base layout, CSP with `frame-ancestors 'none'`, CSRF token + Origin check; prove with `tests/pages.rs::foreign_origin_post_is_403` and `tests/pages.rs::pages_send_csp`
- [x] 6.3 `/login`, `/login/password`, `/login/recovery` (restricted session), `/logout` with generic failure text; starting a passkey sign-in ceremony counts in a `passkey_start:ip` bucket (60 per 15 min), so unauthenticated starts cannot grow `core.webauthn_ceremonies` without bound; prove with `tests/pages.rs::wrong_totp_and_unknown_user_render_same_body` and `tests/pages.rs::restricted_session_only_reaches_account_security`

## 7. Session-backed credential page

- [x] 7.1 `/account/security`: passkey registration/deletion, password + TOTP, recovery codes; restricted sessions may add a first credential and then become full; full sessions need `auth_time` ≤ 10 min for changes; prove with `tests/pages.rs::restricted_session_enrolls_passkey_and_upgrades`, `tests/pages.rs::restricted_session_cannot_delete_passkey` and `tests/pages.rs::stale_full_session_reauthenticates`

## 8. First-run bootstrap

- [x] 8.1 Setup token while no instance admin exists, logged URL, `<server.data_dir>/setup-token` 0600; prove with `tests/bootstrap.rs::empty_database_writes_setup_token`
- [x] 8.2 `/setup` creates admin account, first household and a restricted session that continues on `/account/security`, deletes the token file, then 404s; prove with `tests/bootstrap.rs::setup_creates_admin_and_household_once` and `tests/bootstrap.rs::concurrent_setup_creates_one_account`
- [x] 8.3 Wrong token is 404 and counts toward `setup:ip`; prove with `tests/bootstrap.rs::wrong_token_is_rate_limited`
- [x] 8.4 Wire `Identity::start` and `protocol_router` into the `stube` binary (`routes()` follows with the first `/api/v1` group, 21; the token verifier is wired in 14.4); `Identity::start` also runs `Throttle::sweep` every 15 minutes; the listener is served with `into_make_service_with_connect_info::<SocketAddr>()`, since the pages refuse requests without a recorded client address; prove with `stube` test `setup_page_reachable_on_fresh_start`

## 9. Signing keys, JWKS, discovery and resource metadata

- [x] 9.1 Migration `0006_oauth` (all OAuth tables in design.md §3, `consent_grants` tenant-isolated); EdDSA and RS256 key generation sealed with `Sealer`; prove with `tests/keys.rs::first_boot_creates_one_active_key_per_alg`
- [x] 9.2 Rotation per design.md §9 with a fake clock; prove with `tests/keys.rs::hourly_checks_create_one_pending_key`, `tests/keys.rs::next_key_published_before_use` and `tests/keys.rs::retired_key_still_in_jwks_for_24h`
- [x] 9.3 `/oauth/jwks.json`, `/.well-known/oauth-authorization-server`, `/.well-known/openid-configuration` (RS256 + EdDSA ID token algs, prompt values); prove with `tests/discovery.rs::metadata_lists_s256_only_and_no_implicit` and `tests/discovery.rs::id_token_algs_include_rs256`
- [x] 9.4 `/.well-known/oauth-protected-resource` for `/api` and `links` in `/.well-known/stube`; prove with `tests/discovery.rs::api_resource_metadata_points_at_issuer` and `tests/discovery.rs::stube_discovery_has_oauth_links`

## 10. Client registry and dynamic registration

- [x] 10.1 Seed `stube-app` (no loopback redirect) and `stube-cli` (no redirects, no grants); prove with `tests/clients.rs::first_party_client_cannot_be_deleted` and `tests/clients.rs::stube_app_has_no_loopback_redirect`
- [x] 10.2 Redirect URI validation and matching (exact, loopback port exempt for clients that registered loopback); prove with `oauth::redirect::tests::trailing_slash_does_not_match` and `oauth::redirect::tests::loopback_port_may_differ`
- [x] 10.3 `POST /oauth/register` rejecting `client_credentials`, `token-exchange`, `jwks_uri`; 10/h per IP; sweep of unused dynamic clients; prove with `tests/dcr.rs::client_credentials_registration_rejected` and `tests/dcr.rs::eleventh_registration_rate_limited`
- [x] 10.4 Seed `stube-app` with the claimed `https://stube.58lab.org/oauth/app-callback` redirect next to the private-use one (RFC 8252 §7.2) and record which redirect is claimed; prove with failing test `tests/clients.rs::stube_app_registers_claimed_https_redirect`
- [x] 10.5 Serve `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association` from `[identity.app_links]` (404 when unset); prove with failing tests `pages::tests::assetlinks_lists_configured_fingerprints` and `pages::tests::aasa_names_app_callback_path`

## 11. Client ID Metadata Documents

- [x] 11.1 SSRF-safe egress client (`no_proxy()`, non-global IPs incl. 0/8, 100.64/10, IPv4-mapped, NAT64 dropped after DNS; port 443; no redirects; 5 s; 5 KB); prove with `egress::tests::private_address_is_refused_before_connect` and `egress::tests::ipv4_mapped_and_cgnat_refused`
- [x] 11.2 CIMD fetch, `client_id` equality, cache 5 min–24 h, 1000-document LRU cap, 20 fetches/h per IP; prove with `tests/cimd.rs::mismatched_client_id_is_invalid_client`, `tests/cimd.rs::cache_respects_max_age_bounds` and `tests/cimd.rs::store_is_capped`
- [x] 11.3 Claude connects: leave out grants a document lists and Stube does not offer, and accept `http://localhost` redirects; prove with `tests/cimd.rs::grants_stube_does_not_offer_are_left_out` and `tests/cimd.rs::localhost_redirect_works_on_any_port`

## 12. Authorization endpoint, prompt and consent

- [x] 12.1 `/oauth/authorize` validation (response_type, PKCE S256 only, error page before redirect validation, `iss` in response); prove with `tests/authorize.rs::plain_pkce_is_invalid_request` and `tests/authorize.rs::unknown_client_renders_error_page`
- [x] 12.2 Household selection, `instance:admin` requests without household, `resource` validation; prove with `tests/authorize.rs::non_member_household_is_access_denied`, `tests/authorize.rs::instance_admin_token_has_no_hh` (asserted on the authorization code; group 13 mints the token) and `tests/authorize.rs::unknown_resource_is_invalid_target` (amended: a household refusal that returns from interactive sign-in ends on a 403 page with one link to the validated redirect URI carrying `error=access_denied`, the original `state` and `iss`, and the default CSP, because Chromium blocks the redirect with the sign-in form's `form-action 'self'`, while an already signed-in session and `prompt=none` still redirect; prove with failing-first `tests/consent.rs::resumed_sign_in_without_household_links_back_with_access_denied`, `tests/consent.rs::household_refusal_link_escapes_state` and `tests/consent.rs::resumed_sign_in_with_unknown_household_links_back`, and guard existing behavior with `tests/consent.rs::household_refusal_still_redirects_without_sign_in`)
- [x] 12.3 `prompt=none|login|consent` and `max_age`; first-party "Continue as" interaction; prove with `tests/authorize.rs::max_age_zero_forces_reauth_and_new_auth_time` (the code's `auth_time`), `tests/authorize.rs::first_party_prompt_none_is_interaction_required`
- [x] 12.4 Consent page and grants (grant written in a `HouseholdTx` of the bound household), scope rules (`core:read|write|admin`, `instance:admin` first-party only, module scopes); prove with `tests/consent.rs::scope_beyond_grant_prompts_again`, `tests/consent.rs::deny_redirects_access_denied` and `tests/authorize.rs::dcr_client_cannot_get_instance_admin` (amended: the page says per area "See" or "See and change", and which account and household the client acts for; `tests/consent.rs::page_says_what_each_area_allows_and_whom_it_acts_for`, `tests/consent.rs::page_for_two_households_says_the_choice_decides`; amended again: an authorization request resumed after interactive sign-in always shows the Allow page for a third-party `/api` request even when a saved grant covers it, because Chromium applies the sign-in page's `form-action 'self'` to the redirect chain; the already-signed-in fast path still skips. Prove with failing-first `tests/consent.rs::resumed_sign_in_shows_allow_even_with_saved_grant` and `tests/consent.rs::resumed_sign_in_deny_redirects_access_denied`; amended once more: the consent-page decision for interactive sign-in return uses presence of the parsed `stube_login` parameter, valid or expired, while the validated marker and lifetime remain only for freshness, `prompt=login`, `max_age` and the pending answer; `prompt=none` still answers silently from a saved grant. Prove with failing-first `tests/consent.rs::resumed_sign_in_after_marker_lifetime_still_shows_allow` and `tests/consent.rs::prompt_none_keeps_silent_with_saved_grant_and_marker`)
- [x] 12.5 `instance:admin` only for a first-party client redirecting to the instance's own `public_url` origin, never `stube-app`, and the "Continue as" page names `instance:admin` and `core:admin` and issues them only after confirmation; prove with failing tests `tests/authorize.rs::stube_app_instance_admin_is_invalid_scope_on_every_redirect`, `tests/authorize.rs::continue_as_names_core_admin_before_issuing` and `tests/authorize.rs::cancelled_admin_confirmation_is_access_denied`

## 13. Token endpoint: code, refresh, ID token

- [x] 13.1 Access token minting per design.md §4 (`at+jwt`, `hh`, `kind`, `sid`, never `link`); prove with `tokens::jwt::tests::access_token_claims_match_spec` and `tests/token.rs::link_kind_request_is_invalid_request`
- [x] 13.2 `authorization_code` grant with verifier check; code replay revokes the family and its `sid`; prove with `tests/token.rs::wrong_verifier_is_invalid_grant` and `tests/token.rs::code_replay_revokes_family_sid`
- [x] 13.3 `refresh_token` grant: atomic rotation (`UPDATE … WHERE rotated_at IS NULL`), reuse revokes family and `sid`, client binding, membership check, expiry, `offline_access`; prove with `tests/refresh.rs::concurrent_refresh_one_wins`, `tests/refresh.rs::reuse_of_rotated_token_revokes_family` and `tests/refresh.rs::removed_member_cannot_refresh`
- [x] 13.4 RS256/EdDSA ID token and `/oauth/userinfo`; client authentication with per-client failure block; prove with `tests/token.rs::id_token_is_rs256_by_default`, `tests/token.rs::id_token_echoes_nonce` and `tests/token.rs::confidential_client_without_secret_is_invalid_client`

## 14. Token verifier, revocation, introspection

- [x] 14.1 `impl TokenVerifier` per resource (audience, kid, skew, `revoked_jti`, `revoked_sids` read per request (≤ 30 s), live role, `token_id`, `session_id`, `auth_time`); prove with `tests/verifier.rs::role_read_from_membership_not_token`, `tests/verifier.rs::revoked_sid_rejected_within_30s` and `tests/verifier.rs::api_verifier_rejects_mcp_audience`
- [x] 14.2 `POST /oauth/revoke` (refresh → family + sid, access → jti; PATs and foreign tokens no-op 200); prove with `tests/revoke.rs::logout_reaches_access_tokens` and `tests/revoke.rs::foreign_client_revocation_is_noop`
- [x] 14.3 `POST /oauth/introspect` limited to the caller's own tokens; prove with `tests/introspect.rs::foreign_token_is_inactive`
- [x] 14.4 Wire `token_verifier(Api)` into the gateway's authentication layer in the `stube` binary; prove with `stube` test `api_accepts_identity_issued_token`
- [x] 14.5 Session cookie never authenticates `/api` or `/mcp` (moved from 6.4: it needs the bearer verifier); prove with `tests/sessions.rs::cookie_is_not_a_bearer`

## 15. Personal access tokens and app passwords

- [x] 15.1 PAT service: step-up, ≤ 365 d, scopes ≤ role, never `instance:admin`, `/api` only (kind `user`), resolve by hash, account/household/membership checks, revoke; prove with `tests/pat.rs::pat_authenticates_in_its_household_only`, `tests/pat.rs::pat_rejected_at_mcp`, `tests/pat.rs::instance_admin_pat_rejected`, `tests/pat.rs::disabled_account_pat_rejected` and `tests/pat.rs::suspended_household_pat_rejected`
- [x] 15.2 Migration `0010_app_passwords` (the design's `0007` predates the migrations that landed first); app password service and `impl stube_sdk::AppPasswordVerifier` (Basic on `/dav/` only, failure bucket, account and household checks); prove with `tests/app_passwords.rs::basic_auth_yields_user_principal`, `tests/app_passwords.rs::rejected_on_api_route`, `tests/app_passwords.rs::sixth_failure_rate_limited`, `tests/app_passwords.rs::valid_password_ignores_login_throttle`, `tests/app_passwords.rs::disabled_account_rejected` and `tests/app_passwords.rs::suspended_household_rejected`
- [x] 15.3 Count a wrong app password after the lookup, so that no limit refuses a valid one (§4); prove with `tests/app_passwords.rs::valid_password_signs_in_while_its_username_is_throttled` and `stube-gateway`'s `an_app_password_refused_with_429_loses_its_exemption`

## 16. Device authorization grant

- [x] 16.1 Client `stube-tv` and `POST /oauth/device_authorization` for first-party clients, with user code alphabet and format, hashed codes, scope list and request limit; prove with `oauth::token::device::tests::user_code_uses_restricted_alphabet` and `tests/device.rs::request_answers_with_both_codes_and_stores_neither`, `only_first_party_clients_of_the_grant_may_ask`, `scopes_stay_within_what_a_device_may_have`, `one_address_cannot_fill_the_table` and `tests/dcr.rs::device_grant_is_not_for_registered_clients`
- [x] 16.2 Polling with `authorization_pending`, `slow_down` (+5 s), `access_denied`, `expired_token`; prove with `tests/device.rs::fast_poll_gets_slow_down`, `simultaneous_polls_redeem_once` and `approved_code_yields_household_bound_tokens`. Redemption checks the membership with `standing_since`, and a sign-out (`sign_out::end_sign_ins`, `Accounts::sign_out_member`) ends approved device codes; prove with `losing_access_ends_an_approved_code` and `sign_out_waits_for_an_approval_under_way`. A device token never satisfies step-up; prove with `device_token_never_counts_as_a_recent_sign_in`
- [x] 16.3 `/device` page with household choice, consent and 10/15 min guess limit; and the grant in discovery; prove with `tests/device_page.rs::allowed_code_signs_the_device_in` and `tests/device_page.rs::eleventh_wrong_code_rate_limited`
- [x] 16.4 The TV in `GET /me/sessions` and its sign-out, the compatibility list and the `verify` skill; prove with `tests/device_page.rs::signing_the_tv_out_ends_its_access`
- [x] 16.5 The user guide "Sign in a TV" with a picture, published once the TV app with phone sign-in is on internal TestFlight (#2835); it says that the app is not in the App Store yet; prove with the website build

## 17. Token exchange and service accounts

- [x] 17.1 RFC 8693 exchange: same client only; inherit `sid`, `auth_time`, absolute expiry; access-token `exp` capped at the subject's; refresh tokens rotate and re-bind their family; prove with `tests/exchange.rs::other_client_cannot_exchange`, `tests/exchange.rs::exchanged_token_does_not_outlive_subject`, `tests/exchange.rs::refresh_exchange_rotates_and_rebinds` and `tests/exchange.rs::revoked_sid_cannot_exchange`
- [x] 17.2 Consent and membership checks on exchange (`consent_required`, `invalid_target`, scope only shrinks); prove with `tests/exchange.rs::instance_admin_cannot_exchange_into_foreign_household` and `tests/exchange.rs::widening_scope_is_invalid_scope`
- [ ] 17.3 Service account service (role member/guest, client of kind `service`, secret rotation) and `client_credentials` grant; prove with `tests/service_accounts.rs::client_credentials_token_is_service_kind` and `tests/service_accounts.rs::admin_role_rejected`
- [x] 17.4 Exchange scope = requested ∩ subject ∩ target consent grant (non-first-party), `core:admin` only for live owner/admin, audience kept unless consent ran for it, narrowed scope and resource persisted on the re-bound family (RFC 8693 §2.1); prove with failing tests `tests/exchange.rs::target_grant_narrower_than_subject_is_consent_required`, `tests/exchange.rs::core_admin_dropped_for_member_role`, `tests/exchange.rs::rebound_family_persists_narrowed_scope` and `tests/exchange.rs::audience_change_without_consent_is_refused`

## 18. Federation login and linking

- [x] 18.1 Migration `0014_federated_identities`; provider service with discovery validation through the egress client and sealed client secret; prove with `tests/federation_providers.rs::issuer_mismatch_rejected` and `tests/federation_providers.rs::client_secret_is_sealed_and_only_replaced_on_request` against a mock OP
- [x] 18.2 Migration `0015_federated_flows`; `/login/federated/{slug}` + callback with PKCE, nonce, `state` bound to a `__Host-stube_fed` cookie and the provider's `auth_time`; prove with `tests/federation.rs::state_mismatch_fails`, `tests/federation.rs::callback_in_other_browser_fails` and `tests/federation.rs::step_up_needs_a_new_upstream_authentication`
- [x] 18.3 `/account/link/{slug}` with step-up and confirmation page; linking only by (`iss`, `sub`); prove with `tests/federation.rs::same_email_does_not_link`, `tests/federation.rs::confirmed_identity_is_linked_and_signs_in`, `tests/federation.rs::link_requires_recent_auth` and `tests/federation.rs::link_csrf_creates_nothing`
- [x] 18.4 Upstream starts count in their own `federated_start:ip` bucket, only once the slug names an enabled provider, and only a navigation starts one; prove with `tests/federation.rs::start_at_no_provider_counts_nothing`, `tests/federation.rs::upstream_starts_are_limited_apart_from_passkeys` and `tests/federation.rs::only_a_navigation_starts_a_sign_in`
- [x] 18.5 One cookie per upstream sign-in, cleared only by its own callback and at most five per browser; prove with `tests/federation.rs::two_tabs_sign_in_side_by_side`, `tests/federation.rs::callback_of_no_sign_in_leaves_the_others_alone` and `tests/federation.rs::browser_keeps_only_the_latest_sign_ins`
- [x] 18.6 A frame starts no upstream sign-in; prove with `tests/federation.rs::frame_starts_no_sign_in`

## 19. Join rules and auto-join offers

- [ ] 19.1 Join rule service: rules start `pending`, only `trusted_for_auto_join` providers, admin approval sets `active`; prove with `tests/join_rules.rs::pending_rule_admits_nobody` and `tests/join_rules.rs::untrusted_provider_rejected`
- [ ] 19.2 Account-creation gate and `/join` offer page (confirm creates membership, decline writes `declined` block, `email_verified` required for domain rules, blocks respected); prove with `tests/join_rules.rs::confirmed_offer_creates_membership`, `tests/join_rules.rs::declined_offer_never_repeats`, `tests/join_rules.rs::unverified_email_gets_no_offer` and `tests/join_rules.rs::member_who_left_is_not_offered`

## 20. `stube admin token` CLI

- [ ] 20.1 `stube admin token --household --account --scope [--kind agent] [--resource api|mcp]` reading `stube.toml` and the database directly; prove with `tests/cli_token.rs::minted_agent_token_verifies_for_mcp` and `tests/cli_token.rs::non_member_account_is_refused`
- [ ] 20.2 Refuse `--kind service|link` and `instance:admin`; exit non-zero without database access; prove with `tests/cli_token.rs::link_kind_refused` and `tests/cli_token.rs::unreachable_database_prints_no_token`

## 21. `/api/v1/me` endpoints

- [x] 21.1 `GET|PATCH|DELETE /me` (deletion emits nothing yet, see group 27), `GET /me/export`, `GET /me/session`, `GET /me/households` with `current`; prove with `tests/api_me.rs::self_promotion_is_validation_error`, `tests/api_me.rs::export_contains_no_secrets`, `tests/api_me.rs::session_matches_principal` and `tests/api_me.rs::current_household_flagged`
- [x] 21.2 `/me/sessions`, `/me/passkeys`, `/me/password`, `/me/recovery-codes` with `step-up-required`; prove with `tests/api_me.rs::stale_auth_time_requires_step_up` and `tests/api_me.rs::third_party_client_cannot_change_password`
- [ ] 21.3 `/me/tokens` and `/me/app-passwords` registered with `ReplaySealed`, and app passwords added to `GET /me/export` (needs group 15); prove with `tests/api_me.rs::pat_replay_body_is_sealed` and `tests/api_me.rs::retried_app_password_create_returns_same_value`
- [x] 21.4 Document the `GET /me/households` response (`MyHouseholds`, `MyHousehold`) so the generated Dart client decodes `id`, `name`, `role` and `current` instead of `void`; additive schema correction, wire shape, authorization and `core_list_households` parity unchanged; prove with `tests/api_me.rs::households_openapi_matches_wire`, `tests/api_me.rs::households_listing_is_refused_without_core_read` and `clients/packages/stube_api/test/my_households_test.dart`
- [x] 21.5 `/me/federated-identities` list and unlink, on `/account/security` too, and linked identities in `GET /me/export` (needs group 18); prove with `tests/api_me.rs::unlinking_only_sign_in_conflicts` and `tests/federation.rs::only_sign_in_cannot_be_unlinked`
- [x] 21.6 Only a first-party Stube app ends a session; prove with `tests/api_me.rs::only_a_stube_app_ends_a_session`

## 22. `/api/v1/household`: household, members, invitations

Requires: authorization group 7 ("Membership hooks, wiring and performance gate")

- [x] 22.1 `POST /households`, `GET|PATCH|DELETE /household` checking `view`, `manage`, `delete` (soft delete via `deleted_at`, sids of the household's families revoked); prove with `tests/api_household.rs::non_admin_cannot_create_household_when_admins_only` and `tests/api_household.rs::deleted_household_tokens_rejected`
- [x] 22.2 Members list (`view_members`), role change and removal (`manage_members`, `manage_owners`), email visibility by role; `household-required` for `instance:admin` tokens; prove with `tests/api_household.rs::member_sees_no_emails`, `tests/api_household.rs::admin_cannot_grant_admin_is_403` and `tests/api_household.rs::instance_admin_token_is_household_required`
- [x] 22.3 Invitations create (`ReplaySealed`)/list/revoke, `/invite/{token}` page and `POST /invitations/accept`; prove with `tests/api_invitations.rs::expired_and_unknown_tokens_are_indistinguishable` and `tests/api_invitations.rs::retried_accept_counts_once`

## 23. `/api/v1/household`: join rules, service accounts, recovery audit

Requires: authorization group 7 ("Membership hooks, wiring and performance gate")

- [x] 23.1 Join rules API (`manage_join_rules`); prove with `tests/api_join_rules.rs::new_rule_is_pending` and `tests/api_join_rules.rs::member_is_403`
- [x] 23.2 Service accounts API (`manage_service_accounts`, `ReplaySealed`) including secret rotation; prove with `tests/api_service_accounts.rs::retried_create_returns_same_secret` and `tests/api_service_accounts.rs::member_is_403`
- [x] 23.3 `GET /household/audit/recoveries` (`view_audit`); prove with `tests/api_household.rs::owner_sees_recovery_audit` and `tests/api_household.rs::member_cannot_read_recovery_audit`

## 24. `/api/v1/admin` instance administration

- [ ] 24.1 Admin guard: `instance:admin` scope + flag, step-up on mutations; accounts list/disable/flag, where setting the flag ends the account's sign-ins; prove with `tests/api_admin.rs::core_admin_token_is_403`, `tests/api_admin.rs::mutation_without_step_up_is_401`, `tests/api_admin.rs::promotion_ends_sign_ins` and `tests/api_admin.rs::disabled_account_tokens_rejected`
- [ ] 24.2 Households list (ID, name, status, created_at, member_count only), create, suspend/resume; join-rule approvals; prove with `tests/api_admin.rs::household_listing_has_no_member_identities` and `tests/api_admin.rs::approval_activates_rule`
- [x] 24.3 Replaced by group 38: a recovery link keeps the account's credentials, as the host-issued one does
- [x] 24.4 Identity providers CRUD with write-only secret; prove with `tests/api_identity_providers.rs::provider_secret_never_returned` and `tests/api_identity_providers.rs::non_admin_gets_403`
- [ ] 24.5 Client list and delete; prove with `tests/api_admin.rs::client_list_is_admin_only`

## 25. Share-link tokens

Requires: authorization group 1 ("Contracts in stube-sdk", adds `LinkTokenIssuer`); authorization group 12 ("Share links: redemption", implements `LinkLookup`)

- [x] 25.1 `impl LinkTokenIssuer` and `/api` verifier support for `kind=link` via `LinkLookup::lookup`; `/mcp` verifier rejects link tokens; prove with `tests/link_tokens.rs::issued_token_verifies_as_link_principal`, `tests/link_tokens.rs::revoked_link_token_is_401`, `tests/link_tokens.rs::link_token_rejected_at_mcp` and `stube` test `auth::tests::revoked_link_token_is_401_on_next_request`

## 26. MCP consent extension

Requires: mcp-host group 1 ("Contribution contract in stube-sdk", task 1.3 `ConsentExtension`)

- [x] 26.1 Consent step calls `needs_consent` for `/mcp`, never skips consent when it returns true, renders `sections`, and records the grant and calls `on_granted` in one `HouseholdTx` of the bound household; prove with `tests/consent.rs::mcp_sections_rendered_and_granted_atomically`, `tests/consent.rs::missing_mcp_approval_forces_consent` and `tests/consent.rs::failed_on_granted_stores_no_grant` (amended: the page renders every extension's sections once per household the person may choose and names the household when there are several; a choice comes back as the checkbox `choice.<household>.<id>`, and an offered choice that is not posted is off. A first-party client has no consent grant but still gets the approval recorded. Authorize asks every applicable extension (none is skipped after an earlier yes) for each household the person may choose, before any `prompt=none` answer; a failing extension counts as needing consent. An `/mcp` request always shows the page, even when no extension needs consent (the page then says an earlier approval is being renewed), which is stricter than the spec asks and fails closed. The cross-resource gap this left open is closed by 26.3; `Identity::set_consent_extensions` attaches the extensions and the server binary does so when `[mcp].enabled`. Further proof: `tests/consent.rs::first_party_client_is_asked_for_the_mcp_approval_too`, `unchecked_choice_is_off_and_forged_choices_are_ignored` and `api_consent_never_touches_the_mcp_extension`, and `stube/tests/mcp_oauth.rs::consent_then_token_opens_an_mcp_session_with_its_tools`, which drives dynamic registration, the consent page, the token endpoint and `/mcp` `initialize` and `tools/list` without inserting an approval by hand)
- [x] 26.2 Token exchange to `resource=<public_url>/mcp` calls `needs_consent` for every client, first-party included, answers `consent_required` while it returns true, and never calls `on_granted`; prove with failing tests `tests/exchange.rs::mcp_audience_without_approval_is_consent_required`, `tests/exchange.rs::first_party_mcp_exchange_needs_approval` and `tests/exchange.rs::exchange_never_writes_mcp_approval` (amended: the check runs whenever the issued token's audience is `/mcp`, so a refresh or access token of an `/mcp` family also needs a live approval for the household and a revoked approval ends narrowing and rebinding with `consent_required`. The token endpoint still never changes the audience: an exchange that names `/mcp` for an `/api` subject answers `consent_required` whether or not an approval exists, because `/mcp` tokens come only from `/oauth/authorize`, where the consent step records the approval)
- [x] 26.3 Bind each consent grant to its resource (`api` or `mcp`) so the two cannot authorize each other, and keep old rows without trusting them: migration `0012_consent_grant_resource` adds `consent_grants.resource` (existing rows become `legacy`, retained, matching neither resource) and re-keys to `(account_id, client_id, household_id, resource)`; authorize, the `/oauth/authorize` fast path and token exchange read the grant of the audience being issued; the account export names each grant's resource; the renewal note is shown only when an extension applies, none needs consent and an `/mcp` grant covers the requested scopes; prove with failing-first `tests/consent.rs::mcp_approval_does_not_silently_authorize_api`, `tests/consent.rs::api_grant_does_not_authorize_mcp`, `tests/consent.rs::api_and_mcp_grants_coexist_and_each_covers_only_its_resource`, `tests/consent.rs::legacy_grant_authorizes_neither_resource_and_is_kept`, `tests/consent.rs::no_renewal_is_claimed_without_an_extension`, `tests/consent.rs::no_renewal_is_claimed_when_the_person_never_gave_an_mcp_grant`, `tests/exchange.rs::api_grant_does_not_cover_an_mcp_exchange`, `tests/exchange.rs::mcp_grant_does_not_cover_an_api_exchange`, `tests/exchange.rs::legacy_grant_covers_no_exchange`, `tests/api_me.rs::export_names_the_resource_of_each_consent_grant` and the migration test `lib.rs::tests::old_consent_grants_survive_as_legacy_beside_per_resource_grants` (amends the in-flight design Decisions 3 and 6, the `oidc-provider` Consent requirement and the `accounts` export; a third-party client re-consents once per household after the upgrade)

## 27. Household, membership and token events

Requires: jobs-and-events group 11 ("Event outbox")

- [ ] 27.1 Declare and publish `household.created|deleted` and `membership.created|updated|removed` through `Events::publish(&mut HouseholdTx, …)`, one `membership.removed` per household on account deletion, and `token.revoked` (sid, reason) on every early revocation; prove with `tests/events.rs::logout_emits_token_revoked`, `tests/events.rs::invitation_accept_emits_membership_created`, `tests/events.rs::account_deletion_emits_removed_per_household` and `tests/events.rs::rolled_back_removal_emits_nothing`

## 28. Household purge and hard delete

Requires: jobs-and-events group 13 ("Router and delivery lanes", subscribers and `lanes_passed`); jobs-and-events group 6 ("Recurring jobs")

- [ ] 28.1 `household.deleted` subscriber purging identity's household-bound rows in `InstanceTx`; prove with `tests/purge.rs::identity_rows_of_deleted_household_removed`
- [ ] 28.2 Recurring instance job hard-deleting `core.households` only when `household_purge_after_days` have passed and `Events::lanes_passed` is true for the `household.deleted` event; prove with `tests/purge.rs::household_row_deleted_after_grace_period`, `tests/purge.rs::household_row_kept_before_grace_period` and `tests/purge.rs::household_row_kept_while_a_lane_lags`

## 29. Conformance and hardening

- [ ] 29.1 Run the OpenID Foundation conformance suite (Basic OP, Config OP) in CI against a seeded instance; prove with CI job `oidc-conformance` passing
- [ ] 29.2 `cargo-fuzz` target for the token endpoint form parser and JWT verifier; prove with `fuzz_token_request` running 10 min without crash in CI
- [ ] 29.3 No admin response, idempotency record or log line contains secret material; prove with `tests/secrets_leak.rs::admin_responses_contain_no_secrets` and `tests/secrets_leak.rs::idempotency_rows_hold_no_plaintext_secrets`

## 30. OpenAPI and Dart client

- [ ] 30.1 Annotate `/api/v1` identity routes for the generated OpenAPI document; prove with `api-gateway` snapshot test `openapi_includes_identity_paths`
- [ ] 30.2 Regenerate the Dart API client in `clients/` and update `stube_core` for the new paths; prove with `dart analyze --fatal-infos` and `stube_core` tests passing
- [x] 30.3 `stube_core` uses each app's own redirect (mobile-apps A39); prove with failing `stube_core` test `redirect_is_the_apps_own_scheme`

## 35. Offer recovery codes

- [x] 35.1 After the first sign-in method, offer recovery codes (copy, download, "Later"), remind on `/account/security` while there are none, and resume the authorization request a recovery-code sign-in came with (marked, forgotten on any other session change); prove with `tests/pages.rs::a_first_sign_in_method_leads_to_saving_recovery_codes`, `a_recovery_code_sign_in_returns_to_the_app_that_asked`, `later_returns_to_the_app_after_the_last_recovery_code`, `only_a_marked_app_request_is_remembered`, `a_page_visit_while_held_back_changes_nothing_remembered`, `signing_out_and_signing_in_again_forget_the_remembered_place` and `the_recovery_code_page_says_what_to_do_without_a_code`
- [x] 35.2 Say in web settings when there is no recovery code (`GET /api/v1/me/recovery-codes`), and mention old codes only when a set replaces unused ones; prove with `tests/api_me.rs::recovery_code_status_says_whether_one_is_left`, `tests/pages.rs::a_first_sign_in_method_leads_to_saving_recovery_codes` and `recovery_codes_missing_is_said_until_a_set_exists` in `web/system`

## 32. Former members

- [x] 32.1 `GET /api/v1/household/former-members` for household owners, with a typed OpenAPI response and the regenerated Dart client; prove with `tests/api_household.rs::owner_lists_those_who_left_or_were_removed` and `only_an_owner_lists_former_members`

## 33. Use another account

- [x] 33.1 "Use another account" on the "Continue as" and consent pages; prove with `tests/consent.rs::use_another_account_ends_the_session_and_resumes_the_same_request`, `another_session_cannot_switch_the_account` and `continue_as_page_offers_another_account`

## 34. Host-issued recovery link

- [x] 34.1 `stube admin recovery-link <username>` and `/recover/<token>`: one use, one hour, restricted session, earlier sessions ended, audited without an issuer (migration 17 makes `recovery_audit.issued_by` nullable); prove with `tests/recovery_link.rs::a_link_signs_in_once_to_add_a_method_and_ends_other_sessions`, `an_old_or_replaced_link_does_nothing`, `there_is_no_link_for_an_unknown_name`, `tests/api_household.rs::owner_sees_a_link_made_on_the_server_host` and `stube/tests/recovery_link_cli.rs`

## 36. Words and a way in after an invitation

- [x] 36.1 A new account is told to add a sign-in method now instead of that it is recovering, and a joined or full session links to Stube; prove with `tests/invite_page.rs::visitor_creates_account_joins_and_continues_to_security` and `signed_in_account_confirms_with_csrf`.

## 37. An invitation makes an account only with its first sign-in method

- [x] 37.1 An account, its membership, the use of the invitation and a first password or passkey are saved in one transaction, or none; prove with `tests/invite_join.rs`.
- [x] 37.2 The invite page takes the first passkey, or password and code, before the account exists, and counts guesses sent by POST against the address; prove with `tests/invite_page.rs` (`visitor_adds_a_password_and_joins_at_once`, `visitor_adds_a_passkey_and_joins_at_once`, `leaving_the_page_or_a_wrong_code_keeps_the_invitation_and_the_name`, `taken_username_is_409_and_creates_nothing`, `guessing_links_by_post_is_rate_limited_too`) and `tests/invite_join.rs` (a link that dies during set-up, one new-member event, a sign-up ceremony that works once, expires and adds nothing to an account).

## 40. Lasting access needs a recent sign-in

A stolen access token must not be enough to make an owner or admin invitation, or a service account secret, that outlives the sign-in.

- [x] 40.1 Creating an owner or admin invitation, creating a service account and rotating its secret need step-up; prove with `tests/api_invitations.rs::owner_and_admin_invitations_need_a_recent_sign_in` and `tests/api_service_accounts.rs::secrets_need_a_recent_sign_in`
- [x] 40.2 Web Admin asks for the sign-in in its own dialog and then shows the link, or keeps the form when the person cancels; prove with `web/shell/test/browser/invitation-step-up.test.ts`
- [x] 40.3 Promoting a member to owner or admin needs step-up, decided on the role they have when the change is saved; demotions do not; prove with `tests/api_household.rs::promotion_to_owner_or_admin_needs_a_recent_sign_in`
- [x] 40.4 Web Admin asks for the sign-in and then changes the role, or shows the old role when the person cancels; prove with `web/shell/test/browser/role-step-up.test.ts`

## 38. Recovery link from web Admin

An administrator can let a locked-out person back in without a terminal on the server.

- [x] 38.1 `POST` and `DELETE /api/v1/admin/accounts/{id}/recovery-link` for instance admins with step-up, on the code path of group 34; prove with `tests/api_recovery_links.rs`: `an_admins_link_lets_the_person_back_in_once_and_ends_other_sign_ins`, `only_an_instance_admin_may_make_or_revoke_a_link`, `a_link_needs_recent_authentication`, `there_is_no_link_for_an_administrator_or_an_unknown_account`, `an_expired_replaced_or_revoked_link_does_nothing`, `a_link_dies_with_the_rights_behind_it`, `tests/recovery_link.rs`: `a_used_link_marks_its_own_audit_entry`, `a_link_from_before_the_update_still_marks_its_audit_entry`, and `stube/tests/admin_recovery_link.rs::a_link_is_never_stored_or_replayed_and_has_no_tool`
- [x] 38.2 `GET /api/v1/admin/accounts` with a waiting link's expiry, and the audit entry naming the admin; prove with `tests/api_recovery_links.rs::an_admin_sees_waiting_links_and_owners_see_who_made_them`
- [x] 38.3 Admin → Sign-in makes, shows once and revokes a link, naming the person, also for an instance admin without a household role; prove with `web/system/test/admin/recovery-links.test.ts`. A stale admin sign-in is renewed as administrator; prove with `web/shell/test/api.test.ts::stale_admin_sign_in_asks_for_admin`

## 39. Retry after a lost refresh reply

- [x] 39.1 Migration `0018_refresh_retry` and the retry in the `refresh_token` grant; prove with `tests/refresh_retry.rs` (`a_lost_reply_can_be_retried`, `a_retry_after_60_seconds_revokes`, `the_window_does_not_restart`, `a_used_successor_ends_the_retry`, `the_discarded_successor_revokes`, `the_fourth_retry_revokes`, `parallel_retries_leave_one_live_token`, `a_retry_racing_the_successor_ends_the_family`, `a_retry_racing_a_revocation_leaves_nothing`, `another_client_cannot_retry`, `a_revoked_family_or_lost_membership_wins`, `a_token_spent_by_an_exchange_is_not_retried`, `a_retry_does_not_extend_the_family`)
- [x] 39.2 A retry ends the family's earlier access tokens and the web sessions and handoff codes begun since the rotation; prove with `tests/refresh_retry.rs::access_from_the_discarded_reply_stops`, `access_from_replies_of_the_same_second_stops`, `retries_cannot_push_token_times_far_ahead` and `web_sessions_from_the_discarded_reply_stop`, and with `stube-web`'s `tests/handoff.rs::a_discarded_reply_of_the_same_second_hands_off_nothing` and `a_code_made_while_the_retry_waits_is_refused`
- [x] 39.3 The apps cancel a timed-out refresh, retry in time and store the new token before using it; prove with `stube_core`'s `test/token_manager_test.dart::a_refresh_that_timed_out_is_cancelled_and_asked_again` and `test/refresh_retry_live_test.dart` against a real server that loses the reply, and `clients/apps/photos/test/app_root_binding_retry_test.dart`
- [x] 39.4 A sign-out cannot deadlock with a retry, a clock set back never lengthens an access token, and a retry decides after it waited; prove with `tests/sign_out.rs::a_sign_out_waits_for_a_refresh_retry` and `tests/refresh_retry.rs` (`a_clock_set_back_a_little_only_delays_a_refresh`, `a_clock_set_back_a_little_only_delays_a_retry`, `a_clock_set_back_far_needs_a_new_sign_in`, `a_retry_that_waits_past_60_seconds_revokes`)
- [x] 39.5 The retry reaches MCP clients through the assembled server; prove with `stube`'s `tests/mcp_oauth.rs::discovered_public_client_with_offline_access_refreshes_and_lists_tools`

## 41. The authenticator key only on request

- [x] 41.1 `/account/security` and Settings → Security hold no authenticator key until "Set up authenticator app"; a full session gets none from the page and a link to Settings; prove with failing tests `tests/pages.rs::the_authenticator_key_shows_only_after_the_button`, `tests/pages.rs::a_full_session_never_gets_the_authenticator_key` and `security.test.ts::authenticator_key_shows_only_after_the_button_and_not_after_leaving`
- [x] 41.2 The key on `/account/security` and on an invitation also as a QR code with a copy button; prove with failing tests `tests/pages.rs::the_authenticator_key_shows_only_after_the_button` and `tests/invite_page.rs::the_invitation_draws_its_key_as_a_code_to_scan`
- [x] 41.3 Settings draws the key as a QR code, names its button after what the account has (`password_sign_in` on `GET /me`), and all three places say how to scan or type it; prove with failing tests `tests/api_me.rs::me_says_whether_a_password_signs_in`, `security.test.ts::shown_key_is_a_code_to_scan_and_can_be_copied`, `account_with_a_password_offers_to_change_it`, `security-no-qr.test.ts` and, for the key readable in full on a phone, `setup-key.test.ts`

## 31. Final verification

- [ ] 31.1 Run `make check` and the project `verify` skill; both pass with no warnings
