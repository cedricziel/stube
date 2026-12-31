# Tasks

Each group is one PR and remains unchecked until implemented. The capability uses existing Photos routes; it adds no server route or MCP surface. Each implementation task names the failing tests that prove it before production code is written.

## 1. stube_core: Library API and account authorization path (scope `sdk`)

Group 1 is an approved capability-level sequencing exception and intentionally has no group-level `Requires:` line: the group checker cannot express these narrower prerequisites. Before implementation, verify on `origin/main` that the authenticated routes `GET /api/photos/v1/timeline/buckets`, `GET /api/photos/v1/timeline/buckets/{key}`, and `GET /api/photos/v1/assets/{id}/thumbnail/thumb` are shipped; that generated `PhotosApi.listTimelineBuckets`, `PhotosApi.getTimelineBucket`, and `PhotosApi.getAssetThumbnail` methods are shipped; and that the existing signed-in `AccountSession` flow is shipped. If any capability is absent, stop and report that capability instead of waiting for or claiming completion of all of photos groups 12/20 or mobile-apps group 37. Downstream dependencies in groups 2–4 and the mobile-apps 38.1 gate remain in force.

- [x] 1.1 Add the smallest account-bound Library client facade over the shipped bucket-list, bucket-contents, and authenticated `thumb` calls; use only the active `AccountSession`, carry the server-provided `thumb_v`, and reject stale session or refresh-generation successes and errors, including credential-preparation notifications. A terminal Library 401 surfaces a scoped reauthentication problem without signing out the selected account. Do not add a server endpoint or local authorization/cache layer. Prove with `library_api_uses_active_account_for_timeline_buckets`, `library_api_uses_active_account_for_bucket_contents`, `library_api_rejects_non_account_sessions_without_requests`, `library_thumbnail_uses_active_session_and_thumb_version`, `library_session_and_generation_discard_stale_results`, `library_discards_stale_bucket_errors`, `library_discards_stale_thumbnail_errors`, `library_generation_is_checked_at_thumbnail_response_headers`, `library_generation_is_checked_before_initial_transport_send`, `library_session_is_checked_before_initial_transport_send`, `library_generation_change_during_refresh_blocks_auth_replay`, `library_terminal_401_surfaces_without_signing_out_account`, `library_bucket_index_rejects_late_reauth_notification`, `library_bucket_contents_masks_late_reauth_rejection_after_switch`, and `library_thumbnail_masks_late_reauth_rejection_after_refresh` in `clients/packages/stube_core/test/photos_library_api_test.dart`; preserve `owner_album_terminal_401_ends_matching_account_session`, `owner_album_thumbnail_preflight_revocation_preserves_401_after_sign_out`, and `owner_album_thumbnail_replay_preserves_401_after_sign_out` in `clients/packages/stube_core/test/owner_album_contents_client_test.dart`.

## 2. Photos app: visible online Library (scope `app-photos`)

Requires: photos-online-library group 1; mobile-apps group 4 ("stube_ui: layout and list components (scope `ui`)"); mobile-apps group 36 ("Photos app: owner album list (scope `app-photos`)")

- [x] 2.1 Make Library the `StubeScaffold` default, keep Albums beside it, and provide an accessible trailing Account avatar that opens the existing account-selection surface, with no inactive affordances. Prove with `photos_library_is_default_destination`, `photos_library_and_albums_are_adjacent`, `photos_library_account_avatar_has_accessible_name`, `photos_library_account_avatar_opens_existing_picker`, and `photos_library_has_no_inactive_actions` in `clients/apps/photos/test/photos_library_navigation_test.dart`.
- [x] 2.2 Show the authorized online timeline from newest month to older months, group by localized day, bound in-flight month requests to three and thumbnail requests to six, retain at most the active month and its nearest older/newer bodies, and virtualize every row in dense months without truncation. Prove with `photos_library_loads_months_newest_first`, `photos_library_loads_older_months_on_scroll`, `photos_library_never_exceeds_three_bucket_requests`, `photos_library_never_exceeds_six_thumbnail_requests`, `photos_library_retains_only_three_month_bodies`, `photos_library_dense_month_keeps_every_row_reachable`, `photos_library_dense_month_requests_visible_thumbnails_only`, `photos_library_groups_by_localized_day`, `photos_library_includes_unalbumed_library_grants`, and `photos_library_omits_album_only_access`. They live in `clients/apps/photos/test/`: `photos_library_month_loader_test.dart` (`loads_months_newest_first`, `loads_older_months_on_scroll`, `never_exceeds_three_bucket_requests`, `retains_only_three_month_bodies`), `photos_library_thumbnail_loader_test.dart` (`never_exceeds_six_thumbnail_requests`), `photos_library_screen_test.dart` (`dense_month_keeps_every_row_reachable`, `dense_month_requests_visible_thumbnails_only`, `groups_by_localized_day`), and `signed_in_library_navigation_test.dart` (`includes_unalbumed_library_grants`, `omits_album_only_access`).
- [x] 2.3 Implement disabled, denied, empty, loading, retryable error, library-too-large, and thumbnail not-found/derivative-unavailable states. Prove with `photos_library_module_disabled_state`, `photos_library_forbidden_state_does_not_retry`, `photos_library_thumbnail_forbidden_removes_only_asset_and_evicts_decoded_image`, `photos_library_empty_state_has_no_backup_action`, `photos_library_retries_only_failed_request`, `photos_library_library_too_large_is_not_empty_or_retryable`, `photos_library_thumbnail_not_found_removes_only_asset_and_evicts_decoded_image`, `photos_library_unauthenticated_clears_active_library_without_signing_out`, and `photos_library_derivative_unavailable_keeps_item_and_retries_thumb`. They live in `clients/apps/photos/test/`: `photos_library_states_test.dart` (`module_disabled_state`, `forbidden_state_does_not_retry`, `empty_state_has_no_backup_action`, `library_too_large_is_not_empty_or_retryable`), `photos_library_screen_test.dart` (`retries_only_failed_request`, `unauthenticated_clears_active_library_without_signing_out`, `thumbnail_forbidden_removes_only_asset_and_evicts_decoded_image`, `thumbnail_not_found_removes_only_asset_and_evicts_decoded_image`), and `photos_library_thumbnail_retry_test.dart` (`derivative_unavailable_keeps_item_and_retries_thumb`).
- [x] 2.4 Revalidate on foreground return, Library navigation return, and pull-to-refresh; replace successful bucket index and full month bodies; evict removed-asset thumbnails and decoded images; invalidate in-flight results by active session plus refresh generation. Meet responsive acceptance: 390dp uses 3 square columns, 4dp gutters and 20dp insets; 320dp uses 2 columns with a height-aware month heading, in-flow day headings, reachable navigation, and final row above the bar. Prove with `photos_library_revalidates_on_foreground_return_library_return_and_pull_refresh`, `photos_library_replaces_smaller_or_empty_month_body`, `photos_library_replaces_and_prunes_bucket_index`, `photos_library_evicts_removed_asset_thumbnail_and_decoded_image`, `photos_library_ignores_earlier_refresh_generation`, `photos_library_late_thumbnail_body_after_access_loss_is_discarded`, `photos_library_grid_390dp_three_square_columns`, `photos_library_grid_320dp_two_columns_and_reachable_navigation`, `photos_library_short_height_keeps_last_row_above_bar`, `photos_library_account_change_clears_before_reload`, and `photos_library_access_loss_clears_visible_data`. They live in `clients/apps/photos/test/`: `photos_library_layout_lifecycle_test.dart` for all but `photos_library_replaces_smaller_or_empty_month_body`, which lives in `photos_library_month_loader_test.dart`. `signed_in_library_navigation_test.dart` proves the real navigation paths behind two of them: `signed_in_default_loads_unalbumed_library_and_refreshes_on_return` (Albums tab, then a Library tab tap, revalidates once and replaces the visible photo) and `signed_in_library_keyed_account_switch_disposes_loaded_library` (the keyed account switch unmounts the old Library, evicts its decoded image and ignores its late response, which is confirmed in flight before the switch). `photos_library_account_change_clears_before_reload` proves, at screen level and with no pull before the switch, that a loaded Library with an older month still loading is cleared on the first frame of the new session, then ignores that late body under one shared session predicate.

## 3. Photos app: optional still-preview reuse (scope `app-photos`)

Requires: photos-online-library group 2; mobile-apps group 38 ("Photos app: still preview from owner album contents (scope `app-photos`)")

This task is specifically gated on shipped mobile-apps task 38.1; the group-level reference is only the strongest dependency expressible by `check-requires.py`. Do not implement this task before 38.1 ships. Reuse its active-session still-preview lifecycle for Library tiles without broadening it into a viewer.

- [x] 3.1 Enable one still preview from Library only after mobile-apps 38.1 is shipped, retaining Library scroll state on Back and applying the same memory-only lifetime, denial quarantine, and stale-response rules. Add no video playback, original, sharing, selection, or adjacent navigation. Prove with `photos_library_still_preview_reuses_album_preview_contract`, `photos_library_preview_back_retains_scroll_and_month_data`, `photos_library_preview_access_loss_quarantines_only_asset`, `photos_library_preview_late_body_after_back_is_discarded`, `photos_library_preview_is_memory_only`, and `photos_library_preview_offers_only_back` in `clients/apps/photos/test/photos_library_preview_test.dart`.

## 4. Photos app: usage guidance and synthetic captures (scope `app-photos`)

Requires: photos-online-library group 2

- [x] 4.1 Document the Library, what the Photos app saves for offline use and that Hub saves nothing, account/access states, navigation, and retry behavior in `docs/photos-online-library.md`; include the command to reproduce captures and label all sample content as synthetic. Prove with `photos_library_guide_names_what_is_saved_and_synthetic_data` in `clients/apps/photos/test/photos_library_docs_test.dart`.
- [x] 4.2 Add reproducible synthetic captures at 390dp and 320dp/short-height for the Library and its empty/error states; verify the 3-column and 2-column layouts, reachable navigation, no inactive affordances, no real household data, and no device permission prompt. Prove with `photos_library_capture_390dp_synthetic`, `photos_library_capture_320dp_short_height_synthetic`, and `photos_library_capture_states_synthetic` in `clients/apps/photos/test/photos_library_capture_test.dart`.
- [x] 4.3 Run `make check` and the project `verify` skill after the implementation groups land; both pass, and the final task group is reviewed as one cohesive change.

## 5. Photos app: return to newer months (scope `app-photos`)

Requires: photos-online-library group 2

- [x] 5.1 Open the next newer month at its end by scrolling up past the top or with **Newer**, and limit pull to refresh to months where that gesture has no newer month to open. Prove with the `photos_library_screen_newer` tests `scrolling_up_past_the_top_opens_it_at_its_end`, `its_button_opens_it_at_its_end_and_loads_it_when_needed`, `a_pull_refreshes_only_in_the_newest_month`, and `it_leaves_a_failed_older_month_behind` in `clients/apps/photos/test/photos_library_screen_test.dart`.
- [x] 5.2 Let a tap on the shown Library tab go to the top of the month, then to the newest month. Prove with the `photos_library_screen_newer` tests `the_library_tab_goes_to_the_top_then_to_the_newest_month` and `the_library_tab_keeps_the_month_while_selecting` in `clients/apps/photos/test/photos_library_screen_test.dart`.
- [x] 5.3 Change month only after a pull of 60 px past either end. Prove with the `photos_library_screen_newer` tests `only_a_deliberate_pull_changes_the_month_*` in `clients/apps/photos/test/photos_library_screen_test.dart`.
- [x] 5.4 Show the month in the bar while its heading is out of view and announce a change of month (scopes `ui`, `app-photos`). Prove with `the_bar_names_the_month_while_its_heading_is_out_of_view` and `a_change_of_month_is_announced_once` in `clients/apps/photos/test/photos_library_screen_test.dart`, `hub_names_the_month_while_its_heading_is_out_of_view` in `clients/apps/general/test/photos_tab_test.dart`, and `scaffold_shows_the_subtitle_while_it_has_a_value_at_*` in `clients/packages/stube_ui/test/layout/scaffold_test.dart`.

## 6. One list: layout model (scope `app-photos`)

Requires: photos-online-library group 2

Groups 6–12 replace the month-at-a-time behavior of group 5; task 8.3 removes that behavior with its tests.

- [x] 6.1 Say where each month lies in one list, from the bucket counts, the columns and the day groups of loaded months, and find the month at a position. Prove with the `photos_timeline_layout_test.dart` tests `an_unloaded_month_is_estimated_from_its_count`, `a_loaded_month_is_measured_by_its_days`, `months_follow_each_other`, `a_position_names_its_month_and_the_way_into_it`, `positions_outside_the_list_stay_in_it`, `more_columns_make_the_list_shorter`, and `an_empty_library_has_no_height` in `clients/apps/photos/test/`.

## 7. One list: what is kept (scope `app-photos`)

Requires: photos-online-library group 6

- [x] 7.1 Keep the month bodies of a window in view and the nearest month on each side, with at most three month requests in flight and thumbnail bytes for at most 600 tiles. Prove with `keeps_the_months_in_view_and_one_each_side`, `a_jump_drops_months_and_their_requests_left_behind` (`photos_library_month_loader_test.dart`) and `keeps_bytes_for_at_most_600_tiles` (`photos_library_thumbnail_loader_test.dart`).

## 8. One list: the screen (scope `app-photos`)

Requires: photos-online-library group 7

- [x] 8.1 Add the one-list grid: rows of known height for every month, empty tiles for unloaded ones, the months in view, the bar's month name, and the top photo held still while months load, photos arrive or the columns change. Prove with `photos_timeline_rows_test.dart` and the `photos_library_timeline_grid_test.dart` tests `scrolls_from_one_month_into_the_next`, `an_unloaded_month_holds_its_place`, `a_body_arriving_above_does_not_move_the_view`, `new_photos_at_the_top_do_not_move_the_view`, `at_the_newest_end_new_photos_show`, `photos_per_row_keeps_the_top_photo`, `names_the_months_in_view`, `the_bar_names_the_top_month_once_its_heading_is_gone`, and `asks_only_for_thumbnails_on_screen`.
- [x] 8.2 Say in a month's place why its photos are not shown, with Retry where a read can be tried again. Prove with `an_unreadable_month_says_so_in_its_place` in `photos_library_timeline_grid_test.dart`.
- [x] 8.3 Show that list in Photos and Hub in place of the month grid, with return from a photo, offline saved months and pull to refresh at the newest end; remove **Newer**, **Older** and the pull between months. Selection stayed within one month until task 11.1. Previous and Next stay within the month. Prove with the `photos_library_continuous_test.dart` tests `months_in_view_are_loaded`, `an_unsaved_month_says_it_needs_the_server`, `the_library_tab_goes_to_the_newest_photo`, `back_from_a_photo_returns_to_its_tile`, `a_thumbnail_arriving_does_not_cut_the_rows_again`, `a_refresh_with_new_photos_keeps_the_place`, and `a_pull_refreshes_only_at_the_newest_end`.

## 9. One list: the handle (scope `app-photos`)

Requires: photos-online-library group 8

- [x] 9.1 Add the drag handle with its month and year label. Prove with the `photos_library_handle_test.dart` tests `dragging_names_months_from_the_bucket_list`, `nothing_is_requested_while_it_moves`, and `release_loads_what_is_in_view`.

## 10. One list: Go to month and guide (scope `app-photos`)

Requires: photos-online-library group 9

- [x] 10.1 Add **Go to month** and the list's keys. Prove with the `photos_library_go_to_month_test.dart` tests `offers_only_months_with_photos`, `shows_the_month_and_announces_it_once`, and `home_and_end_reach_both_ends`.
- [x] 10.2 Update `docs/photos-online-library.md` and its synthetic captures. Prove with `photos_library_guide_names_the_handle_and_go_to_month` in `photos_library_docs_test.dart`.

## 11. Selection across months (scope `app-photos`)

Requires: photos-online-library group 8

- [x] 11.1 Select loaded photos of several months, up to the 500 one request takes, and say so at the limit; a selected month stays loaded. Amend the month-bound selection text in `mobile-apps`. Prove with `selects_across_months`, `says_when_500_are_selected`, `selected_months_stay_loaded` and `a_removal_prunes_the_selection` in `photos_library_continuous_test.dart`.
- [x] 11.2 Keep the selection through a refresh of the same account: bind it to the new month bodies, drop what is gone, hold Add to album until every selected month was read again, and say why with Retry when one cannot be. Access loss, account change and sign-out still end it. Prove with `app_resume_keeps_the_selection`, `a_replaced_month_keeps_the_photos_still_in_it`, `a_month_no_longer_listed_takes_its_photos`, `an_unreadable_selected_month_holds_add_to_album_until_retry`, `retry_waits_as_the_server_asked`, `a_refresh_closes_the_album_picker`, `overlapping_refreshes_and_late_replies_keep_the_selection`, `a_failed_refresh_keeps_the_selection_for_retry`, `access_lost_ends_the_selection_on_401`, `access_lost_ends_the_selection_on_403` and `a_lost_session_ends_the_selection` in `photos_library_continuous_test.dart`.

## 12. Previous and Next across months (scope `app-photos`)

Requires: photos-online-library group 8

- [x] 12.1 Let Previous, Next and swipe go on into the neighboring month, loading it when needed. Amend `photos-library-still-navigation` (now "Previous and Next follow the list's order across months"). Prove with `next_on_the_last_photo_opens_the_older_month` and `previous_on_the_first_photo_opens_the_newer_month` in `photos_library_still_navigation_test.dart`.

## 13. Date chips instead of day headings (scope `app-photos`)

Requires: photos-online-library group 8

- [x] 13.1 Run a month's days through the same rows and date the first tile of each day with a chip; keep one screen reader heading per day with the full date, before that day's photos; leave month headings and **Go to month** as they are. Prove with `photos_library_grid_dates_the_first_photo_of_each_day`, `photos_library_grid_reads_each_day_as_a_heading_before_it`, `photos_library_grid_chosen_first_photo_keeps_its_day_heading` and `photos_library_grid_date_chip_fits_its_tile_at_2x_text` in `photos_library_month_grid_test.dart`, `an_unloaded_month_is_as_high_as_it_is_loaded` in `photos_timeline_rows_test.dart`, and `shows_the_month_and_announces_it_once` in `photos_library_go_to_month_test.dart`.
- [x] 13.2 Name the year on the chip of a day older than the newest month's year, and keep chips readable in German at large text and over a white picture. Failing test `photos_library_grid_date_chip_names_the_year_of_an_older_one`; `photos_library_grid_german_date_chips_fit_at_2x_text`, and `a_date_chip_reads_over_a_white_picture_in_day` and `_evening` in `stube_ui`.
