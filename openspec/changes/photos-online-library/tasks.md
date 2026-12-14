# Tasks

Each group is one PR and remains unchecked until implemented. The capability uses existing Photos routes; it adds no server route or MCP surface. Each implementation task names the failing tests that prove it before production code is written.

## 1. stube_core: Library API and account authorization path (scope `sdk`)

Requires: photos group 12 ("Timeline buckets"); photos group 20 ("OpenAPI and Dart client (scopes `photos`, `sdk`)"); mobile-apps group 37 ("Photos app: owner album contents (scope `app-photos`)")

- [ ] 1.1 Add the smallest account-bound Library client facade over the existing bucket-list, bucket-contents, and authenticated `thumb` calls; use only the active `AccountSession`, carry the server-provided `thumb_v`, and reject stale session results. Do not add a server endpoint or local authorization/cache layer. Prove with `library_api_uses_active_account_for_timeline_buckets`, `library_api_uses_active_account_for_bucket_contents`, `library_thumbnail_uses_active_session_and_thumb_version`, and `library_session_change_discards_pending_results` in `clients/packages/stube_core/test/photos_library_api_test.dart`.

## 2. Photos app: visible online Library (scope `app-photos`)

Requires: photos-online-library group 1; mobile-apps group 4 ("stube_ui: layout and list components (scope `ui`)"); mobile-apps group 36 ("Photos app: owner album list (scope `app-photos`)")

- [ ] 2.1 Make Library the `StubeScaffold` default, keep Albums beside it, and provide an accessible trailing Account avatar that opens the existing account-selection surface, with no inactive affordances. Prove with `photos_library_is_default_destination`, `photos_library_and_albums_are_adjacent`, `photos_library_account_avatar_has_accessible_name`, `photos_library_account_avatar_opens_existing_picker`, and `photos_library_has_no_inactive_actions` in `clients/apps/photos/test/photos_library_navigation_test.dart`.
- [ ] 2.2 Show the authorized online timeline from newest month to older months, group by localized day, bound in-flight month requests to three and thumbnail requests to six, retain the server's item order, and use only visible authenticated `thumb` requests. Prove with `photos_library_loads_months_newest_first`, `photos_library_loads_older_months_on_scroll`, `photos_library_never_exceeds_three_bucket_requests`, `photos_library_never_exceeds_six_thumbnail_requests`, `photos_library_groups_by_localized_day`, `photos_library_includes_unalbumed_library_grants`, and `photos_library_omits_album_only_access` in `clients/apps/photos/test/photos_library_screen_test.dart`.
- [ ] 2.3 Implement disabled, denied, empty, loading, retryable error, and thumbnail-derivative-unavailable states. Prove with `photos_library_module_disabled_state`, `photos_library_forbidden_state_does_not_retry`, `photos_library_empty_state_has_no_backup_action`, `photos_library_retries_only_failed_request`, `photos_library_unauthenticated_clears_session_data`, and `photos_library_derivative_unavailable_retries_thumb_only` in `clients/apps/photos/test/photos_library_states_test.dart`.
- [ ] 2.4 Meet the responsive and account-lifecycle acceptance: 390dp uses 3 square columns, 4dp gutters and 20dp insets; 320dp uses 2 columns with a height-aware month heading, in-flow day headings, reachable navigation, and the final row above the bar. Clear data immediately on account/access loss and discard stale response bodies. Prove with `photos_library_grid_390dp_three_square_columns`, `photos_library_grid_320dp_two_columns_and_reachable_navigation`, `photos_library_short_height_keeps_last_row_above_bar`, `photos_library_account_change_clears_before_reload`, `photos_library_access_loss_clears_visible_data`, and `photos_library_late_thumbnail_body_is_discarded` in `clients/apps/photos/test/photos_library_layout_lifecycle_test.dart`.

## 3. Photos app: optional still-preview reuse (scope `app-photos`)

Requires: photos-online-library group 2; mobile-apps group 38 ("Photos app: still preview from owner album contents (scope `app-photos`)")

This task is specifically gated on shipped mobile-apps task 38.1; the group-level reference is only the strongest dependency expressible by `check-requires.py`. Do not implement this task before 38.1 ships. Reuse its active-session still-preview lifecycle for Library tiles without broadening it into a viewer.

- [ ] 3.1 Enable one still preview from Library only after mobile-apps 38.1 is shipped, retaining Library scroll state on Back and applying the same memory-only lifetime, denial quarantine, and stale-response rules. Add no video playback, original, sharing, selection, or adjacent navigation. Prove with `photos_library_still_preview_reuses_album_preview_contract`, `photos_library_preview_back_retains_scroll_and_month_data`, `photos_library_preview_access_loss_quarantines_only_asset`, and `photos_library_preview_late_body_after_back_is_discarded` in `clients/apps/photos/test/photos_library_preview_test.dart`.

## 4. Photos app: usage guidance and synthetic captures (scope `app-photos`)

Requires: photos-online-library group 2

- [ ] 4.1 Document the online-only Library, account/access states, navigation, and retry behavior in `docs/photos-online-library.md`; include the command to reproduce captures and label all sample content as synthetic. Prove with `photos_library_guide_names_online_only_scope_and_synthetic_data` in `clients/apps/photos/test/photos_library_docs_test.dart`.
- [ ] 4.2 Add reproducible synthetic captures at 390dp and 320dp/short-height for the Library and its empty/error states; verify the 3-column and 2-column layouts, reachable navigation, no inactive affordances, no real household data, and no device permission prompt. Prove with `photos_library_capture_390dp_synthetic`, `photos_library_capture_320dp_short_height_synthetic`, and `photos_library_capture_states_synthetic` in `clients/apps/photos/test/photos_library_capture_test.dart`.
- [ ] 4.3 Run `make check` and the project `verify` skill after the implementation groups land; both pass, and the final task group is reviewed as one cohesive change.
