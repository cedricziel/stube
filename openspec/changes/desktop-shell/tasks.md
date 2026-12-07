# Tasks

Each numbered group is one PR under about 500 changed lines and lands its tests and docs. Write the named failing test first and watch it fail. Web unit tests use Vitest; browser-only behaviour uses Vitest browser mode with Playwright; end-to-end tests use `web/e2e`. Rust tests use the `stube-db` harness. Commit scopes: `ui`, `server`, `openspec`, `ci`. Every group that shows a surface adds a `vitest-axe` test; the groups that change layout add a golden screenshot. `TODO-REQUIRES` marks a dependency on a change that is not merged at the time of writing; replace it with the group number before implementing.

## 1. Desktop background preference and appearance plumbing

Requires: client-architecture group 11 ("Desktop state"); command-palette group 3 ("Shortcut registry, persistence and remapping")

- [ ] 1.1 Accept optional `preferences.background` (`glazed`, `plain` or `sunken`) in `server/crates/stube-web/src/desktop.rs`, keep a state without it valid and default it to `glazed`; reject another value with 400 `urn:stube:problem:validation` and pointer `/preferences/background`; prove with failing tests `server/crates/stube-web/tests/desktop.rs::accepts_background_choice`, `missing_background_is_valid`, `rejects_unknown_background_with_pointer`, `background_does_not_change_etag_behaviour`, and keep the existing link/instance-admin denial tests green.
- [ ] 1.2 Add `Background` to `web/shell/src/desktop/background.ts`, parse and default it in `desktop/persist.ts`, save it through `Persistence`, and expose it through `Appearance`/`appearance.set`; prove with failing tests `web/shell/test/persist.test.ts::background_round_trips`, `missing_background_defaults_to_glazed`, `unknown_background_falls_back_to_glazed`, and `web/shell/test/appearance.test.ts::background_change_persists_with_the_layout`.
- [ ] 1.3 Add the background choice to Settings → Appearance using the existing `RadioGroup` and `appearance` access, and apply `data-background` in `Desktop.svelte`; prove with failing tests `web/system/test/settings/appearance.test.ts::background_radio_reflects_and_saves`, `appearance.test.ts::axe_clean`, and `web/shell/test/browser/desktop-background.test.ts::three_backgrounds_keep_contrast_tokens`.

## 2. Clock service and the status bar

Requires: client-architecture group 16 ("Shell skeleton, boot and module loader"); client-architecture group 23 ("Keyboard model and accessibility"); client-architecture group 26 ("Compact mode")

- [ ] 2.1 Add `web/shell/src/status/clock.ts` with an injected `now`, time zone and locale, minute-aligned ticks, and visibility/online resync; prove with failing tests `web/shell/test/status/clock.test.ts::ticks_at_the_next_minute`, `does_not_tick_every_second`, `resyncs_on_visibility`, `resyncs_on_online`, `uses_the_session_time_zone`, `formats_12_and_24_hour_by_locale`, `dst_boundary_keeps_the_local_time_correct`.
- [ ] 2.2 Add `web/shell/src/status/status-bar.svelte` and the shell grid row, with the account, connection, storage warning, windows, notifications and clock items; keep the dock positions and compact bottom bar intact; prove with failing tests `web/shell/test/status/status-bar.test.ts::renders_all_items_in_order`, `clock_has_a_full_accessible_name`, `narrow_layout_keeps_every_item_reachable`, `compact_layout_keeps_touch_targets`, and `web/shell/test/browser/status-bar.test.ts::f6_reaches_the_status_bar`, `roving_focus_moves_with_arrows`, `two_hundred_percent_text_does_not_clip`.
- [ ] 2.3 Prove the layout with the existing window manager: a maximised window fills the area between status bar and dock and re-clamps when the bar appears; prove with failing tests `web/shell/test/wm.test.ts::maximise_respects_status_bar_area` (fixture area) and e2e `web/e2e/desktop-shell.spec.ts::maximised_window_stops_at_the_status_bar`.
- [ ] 2.4 Add golden screenshots for the status bar at 1440×900 and 390×844 in light, dark and high-contrast themes; prove with `web/shell/test/browser/status-bar.golden.test.ts::matches_golden` and record the images in the PR.

## 3. Calendar popover

Requires: desktop-shell group 2 ("Clock service and the status bar")

- [ ] 3.1 Add pure calendar grid helpers in `web/shell/src/status/calendar.ts` (month matrix, week start from `Intl.Locale#weekInfo` with a Monday fallback, today/selected); prove with failing tests `calendar.test.ts::february_2028_has_29_days`, `week_starts_sunday_for_en_us`, `week_starts_monday_for_de_de`, `month_boundary_moves_to_the_next_month`, `six_rows_for_a_month_that_needs_them`.
- [ ] 3.2 Add `calendar.svelte` as a dialog/popover with grid semantics, roving focus, Arrow/PageUp/PageDown/Home/End/T/Enter/Escape, focus return and no network call; prove with failing tests `calendar.test.ts::arrow_moves_by_day`, `page_up_moves_by_month`, `home_and_end_stay_in_the_week`, `t_selects_today`, `escape_restores_focus_to_the_clock`, `no_request_is_made`, `axe_clean`.
- [ ] 3.3 Prove the calendar in real browsers and at 200 % text; prove with e2e `web/e2e/desktop-shell.spec.ts::calendar_keyboard_only` and `calendar_200_percent_text`.

## 4. Connection and account indicators

Requires: desktop-shell group 2 ("Clock service and the status bar")

- [ ] 4.1 Add `status/connectivity.ts` and the shell-only `onSettled` observer in `context/api.ts`; prove with failing tests `connectivity.test.ts::online_by_default`, `offline_event_sets_offline`, `two_network_failures_set_offline`, `success_restores_online`, `server_error_stays_connected`, `reconnecting_then_online`, `retry_reports_while_running`.
- [ ] 4.2 Add the account indicator and connection item with accessible names, truncation and no email/other-household data; prove with failing tests `status-bar.test.ts::account_names_current_household_and_role`, `account_never_shows_email`, `long_names_truncate_with_full_accessible_name`, `offline_state_is_announced`, and `axe_clean`.
- [ ] 4.3 Prove the offline and reconnect paths in a browser with the fixture server; prove with e2e `web/e2e/desktop-shell.spec.ts::offline_status_and_reconnect`.

## 5. Quick settings and the storage indicator

Requires: desktop-shell group 4 ("Connection and account indicators"); blob-storage group 14 ("Quotas, usage API and MCP tool")

- [ ] 5.1 Add `status/storage.ts` with the `GET /api/v1/storage/usage` read, byte formatting, quota percentage, 90 % warning and the error mapping from the spec; prove with failing tests `storage.test.ts::formats_used_reserved_and_limit`, `no_limit_has_no_warning`, `ninety_percent_shows_warning`, `member_without_household_totals_renders_only_account`, `forbidden_hides_the_group`, `not_found_hides_the_group`, `rate_limited_disables_retry_until_after`, `network_error_keeps_last_known`.
- [ ] 5.2 Add `status/quick-settings.svelte` with connection, storage, notifications and account groups; wire Settings, keyboard overview, notification preferences, push toggle, window overview, Lock and Sign out to their existing actions; prove with failing tests `quick-settings.test.ts::opens_and_returns_focus`, `storage_reads_lazily_once`, `refresh_reads_again`, `sign_out_uses_close_guards`, `no_permission_prompt_before_the_push_action`, `axe_clean`.
- [ ] 5.3 Add the status-bar storage warning and the 200 %/compact layout behaviour; prove with `status-bar.test.ts::storage_warning_at_ninety_percent`, `quick-settings.test.ts::two_hundred_percent_text_scrolls`, `compact.test.ts::quick_settings_is_modal_on_compact`, and e2e `web/e2e/desktop-shell.spec.ts::storage_denied_and_rate_limited`.

## 6. Notification store, API and events

Requires: notifications-and-outbound group 17 ("`stube-notify`: list and detail over REST"); notifications-and-outbound group 18 ("`stube-notify`: read and dismiss over REST"); notifications-and-outbound group 19 ("`stube-notify`: preferences"); notifications-and-outbound group 27 ("Per-recipient event stream end to end"); client-architecture group 22 ("Shared event stream")

- [ ] 6.1 Add `web/shell/src/notifications/store.ts` with list/cursor/unread/filter state, the query shape (session cookie, no recipient parameter), stale/offline/error state and the household generation guard; prove with failing tests `store.test.ts::first_page_sets_unread_and_items`, `next_page_appends_without_duplicates`, `unread_filter_replaces_the_list`, `forbidden_does_not_keep_another_sessions_list`, `rate_limited_stops_retrying`, `household_generation_discards_old_response`, `no_title_or_body_is_written_to_storage`.
- [ ] 6.2 Add read, mark-all and dismiss actions with no optimistic success and no automatic retry, using the shell's `Idempotency-Key`; prove with failing tests `store.test.ts::mark_read_waits_for_success`, `mark_read_failure_keeps_unread`, `mark_all_uses_the_response_count`, `dismiss_404_removes_the_row`, `dismiss_429_keeps_the_row`, `retried_write_reuses_the_key`.
- [ ] 6.3 Wire the shared stream events into the store with debounced refetch on `created`, row updates on `read`, removal on `dismissed` and generation filtering; prove with failing tests `events.test.ts::created_refetches_once_after_250ms`, `created_event_carries_no_text_into_the_store`, `read_event_updates_exact_rows`, `dismissed_event_removes_the_row`, `old_generation_event_is_ignored`, `reset_refetches`.
- [ ] 6.4 Add the preferences read used for category titles and the fallback to category ids; prove with failing tests `preferences.test.ts::category_titles_come_from_preferences`, `preferences_failure_falls_back_to_ids`.

## 7. Notification centre UI

Requires: desktop-shell group 6 ("Notification store, API and events")

- [ ] 7.1 Add `notifications/centre.svelte`: dialog, grouped list, unread badge, mark one/all, dismiss, expand a subjectless notification, open a subject through the existing resolver, empty/loading/error/offline states and focus return; prove with failing tests `centre.test.ts::groups_by_category_and_date`, `collapses_after_five_with_show_more`, `badge_caps_at_99_plus`, `unread_filter_keeps_server_order`, `open_marks_read_then_opens_subject`, `null_subject_expands_without_opening`, `dismiss_failure_keeps_the_row`, `empty_state_offers_preferences`, `offline_labels_the_last_list`, `axe_clean`.
- [ ] 7.2 Wire the status-bar bell and the dock tray slot to one store and one centre; keep the dock's progress-task section owned by `client-architecture` group 25; prove with failing tests `centre.test.ts::two_triggers_share_state`, `progress_tasks_are_not_moved`, `unread_badge_not_in_document_title_or_url`, and `web/shell/test/browser/centre.test.ts::focus_returns_to_the_bell`, `two_hundred_percent_text_scrolls`.
- [ ] 7.3 Prove the centre in real browsers with seeded notifications; prove with e2e `web/e2e/notifications.spec.ts::mark_read_and_dismiss`, `notification_from_another_member_does_not_appear` (API fixture asserts the server scoping), `axe_notification_centre`.

## 8. Web Push registration and service-worker clicks

Requires: notifications-and-outbound group 24 ("Web Push: keys, discovery and subscription REST"); client-architecture group 9 ("`stube-web`: bundle serving and validation")

- [ ] 8.1 Replace the `/sw.js` stub with push/click handling and the same-origin allow-list; prove with failing tests `web/shell/test/sw.test.ts::foreign_link_opens_root`, `open_query_is_allowed`, `notifications_query_is_allowed`, `app_path_is_allowed`, `other_root_query_opens_root`, `focuses_existing_tab_and_posts_target`, `does_not_cache`.
- [ ] 8.2 Add the device registration flow (permission only inside the click, VAPID key, subscribe, POST, 409/503/denied states) in quick settings and Settings → Notifications; prove with failing tests `push.test.ts::no_request_without_the_click`, `denied_permission_explains_once`, `unconfigured_hides_toggle`, `subscription_limit_links_to_settings`, `re_register_same_endpoint_is_idempotent`, and e2e `web/e2e/notifications.spec.ts::push_click_opens_the_centre`.
- [ ] 8.3 Add the push-preview behaviour check: a notification with `push_preview: false` shows "New notification" and no body while the in-app row is unchanged; prove with failing test `push.test.ts::preview_off_hides_title_and_body_in_push_only`.

## 9. Desktop context menu and background picker

Requires: desktop-shell group 1 ("Desktop background preference and appearance plumbing")

- [ ] 9.1 Add `desktop/menu.svelte` and the desktop surface focus/`contextmenu`/Shift+F10 path; prove with failing tests `menu.test.ts::right_click_background_opens`, `right_click_window_does_not_open`, `shift_f10_opens_at_centre`, `escape_restores_focus`, `items_are_in_order`, `no_window_actions`, `axe_clean`.
- [ ] 9.2 Wire the four actions: command palette, wallpaper picker, Appearance settings and the command palette keyboard overview; prove with failing tests `menu.test.ts::palette_action_uses_the_existing_entry`, `wallpaper_action_changes_background`, `appearance_action_opens_settings_at_appearance`, `shortcuts_action_opens_the_palette_overview`, `no_local_shortcut_list`.
- [ ] 9.3 Add the background picker component shared by the menu and Settings (same `appearance` writer), plus the offline "saved when back online" message and reconnect save; prove with failing tests `background.test.ts::menu_and_settings_share_the_writer`, `offline_choice_applies_for_the_session`, `reconnect_saves_once`, and e2e `web/e2e/desktop-shell.spec.ts::background_survives_reload`.
- [ ] 9.4 Add a golden screenshot per background in light and dark themes; prove with `web/shell/test/browser/background.golden.test.ts::matches_golden`.

## 10. Window overview

Requires: desktop-shell group 2 ("Clock service and the status bar")

- [ ] 10.1 Add `desktop/overview.svelte` listing every window with app, title and state, focused marker, empty state and no thumbnails; prove with failing tests `overview.test.ts::lists_every_window`, `marks_the_focused_window`, `labels_minimised_and_snapped`, `empty_state_offers_palette`, `does_not_hide_minimised_windows`, `axe_clean`.
- [ ] 10.2 Add the status-bar Windows item and quick-settings entry, the roving grid keyboard, Enter/Space focus/restore, Escape and focus return; prove with failing tests `overview.test.ts::arrow_moves_by_card`, `enter_focuses_and_restores`, `escape_returns_focus`, `opening_and_closing_changes_nothing`, `close_action_is_absent`, `two_hundred_percent_text_scrolls`, and e2e `web/e2e/desktop-shell.spec.ts::overview_restores_a_minimised_window`.

## 11. Manual lock screen

Requires: desktop-shell group 2 ("Clock service and the status bar"); client-architecture group 15 ("BFF refresh, switching, step-up and sign-out")

- [ ] 11.1 Add `desktop/lock.svelte` and the lock state: inert/aria-hidden shell, opaque overlay, focus to Unlock, preserved windows and background surfaces; prove with failing tests `lock.test.ts::locks_and_makes_the_shell_inert`, `windows_stay_mounted`, `focus_is_contained`, `background_surface_keeps_running`, `clock_still_ticks`, `sign_out_warns_and_skips_hidden_guards`, `axe_clean`.
- [ ] 11.2 Wire Unlock to `reauth("step_up")`, refresh the session, keep the lock on cancel/failure, and take the redirect path when the popup is blocked; prove with failing tests `lock.test.ts::successful_step_up_unlocks`, `cancel_keeps_the_lock`, `failure_keeps_the_lock_with_problem`, `popup_blocked_saves_and_redirects`, `offline_unlock_explains_and_stays_locked`.
- [ ] 11.3 Hold a notification or push target while locked and open it once after unlock; discard it on sign-out/reload; prove with failing tests `lock.test.ts::allowed_push_target_is_held`, `foreign_push_target_is_discarded`, `target_opens_once_after_unlock`, `target_is_discarded_on_signout`, and e2e `web/e2e/desktop-shell.spec.ts::lock_unlock_with_step_up`.
- [ ] 11.4 Add lock to the account menu and quick settings and prove the 200 %/narrow layout and axe clean state.

## 12. Help entry points, docs and final verification

Requires: command-palette group 3 ("Shortcut registry, persistence and remapping"); desktop-shell groups 1–11

- [ ] 12.1 Prove the shell keeps no second shortcut table: `web/shell/test/keys.test.ts::shortcut_overview_imports_the_palette_registry` and `no_hard_coded_shortcut_list_in_shell` (source assertion); the quick settings and desktop menu open the palette's overview. This task changes only entry points; the overview itself is command-palette group 3.3.
- [ ] 12.2 Update `.claude/skills/stube-ui/SKILL.md` (status bar, quick settings, notification centre, overview, lock, background, test recipe), `.claude/skills/ui-components/SKILL.md` only if a new shared component is promoted, and `.claude/skills/verify/SKILL.md` (status bar, notification centre, lock/unlock, background) with the commands that prove each. Verify the skill inventories against the code.
- [ ] 12.3 Run `make check` (including `web-check`, `tokens-check` and `api-check` if the OpenAPI document changed in the same tree) and the project `verify` skill; run the Playwright suite in Chromium, Firefox and WebKit, including the golden and axe tests. Record the results in the PR.
