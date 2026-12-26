# Tasks

One group, one PR. Land them in the order 1, 3, 4, 2, 5, 7, 6: sharing from the phone comes before the web. Sharing is switched on only by group 5, after an owner who leaves is handled (group 2).

## 1. Core: share events

- [x] 1.1 Publish `dev.stube.core.share.created|updated|deleted` in the service transaction and declare the event types (`authorization` task 13.1, share part); prove with `events::tests::share_created_event_commits_with_share`, `denied_share_emits_nothing` and `role_change_emits_share_updated`.

## 2. Core and Photos: an owner who leaves

- [x] 2.1 Publish `dev.stube.core.membership.updated|removed` (`identity` task 27.1, membership part); prove with `tests/events.rs::account_deletion_emits_removed_per_household` and `rolled_back_removal_emits_nothing`.
- [x] 2.2 Show the rejoin bug (issue #1447) with `rejoined_member_gets_home_and_albums_back`, and fix it.
- [x] 2.3 Add the account of a home space to Files event data and record it in Photos for the space; prove with `events::tests::home_file_event_names_its_account`.
- [x] 2.4 Leave shared albums behind: withdraw other people's photos, the household owners' list and delete over REST, the return of a rejoining owner and the delete with an account; prove with `members::tests::left_behind_album_keeps_its_audience_and_has_no_owner`, `third_party_photo_is_withdrawn`, `household_owner_lists_and_deletes_without_photos`, `member_cannot_list_left_behind_albums`, `rejoined_owner_gets_the_album_back` and `deleted_account_takes_its_albums`.

## 3. Photos: grants

- [x] 3.1 Write and remove `in_album` tuples by the pass-on rule, for the listed copy and the paired clip, with `photos.curation-check`; declare `curate` as `source->edit` only; prove with `curation::tests::view_only_photo_gets_no_grant`, `manager_with_view_only_gets_no_grant`, `revoked_right_withdraws_the_photo`, `expired_right_is_withdrawn_by_the_sweep` and `identical_copy_takes_over_a_deleted_one`.

## 4. Photos: viewer reads

- [x] 4.1 `filter=shared`, album read and item list for viewers over REST and MCP; prove with `albums::tests::viewer_sees_passed_on_photos_only`, `member_without_share_gets_not_found`, `rest_and_mcp_agree` and `own_copy_changes_nothing`.
- [x] 4.2 The owner's count of photos not shown to others; prove with `albums::tests::owner_learns_how_many_others_do_not_see`.
- [x] 4.3 `private, no-cache` derivatives for callers without `library`; prove with `http::tests::album_only_thumbnail_is_not_immutable`.
- [x] 4.4 Name a download by time taken for callers without `library`; prove with `http::tests::album_only_download_carries_no_file_name`.
- [x] 4.5 Regenerate the Dart client (`make api-client`).

## 5. Sharing switched on

- [x] 5.1 Members-only relations in `AuthzTypeDef` and the engine; `photos/album#viewer` accepts accounts and household members only; no `editor` share role; prove with `engine::tests::guest_gets_nothing_from_members_only_tuple`.
- [x] 5.2 `ObjectResolver` for `photos/album` and a documented MCP parity exemption for sharing; prove with `tests/photos_albums.rs::owner_shares_and_viewer_reads`, `album_link_creation_is_refused` and `asset_share_creation_stays_not_found`.

- [x] 5.3 A share and an added photo show the album's photos at once; prove with `tests/photos_albums.rs::a_shared_album_shows_its_photos_at_once` and `curation::tests::a_share_passes_photos_on_while_a_debounced_check_waits`.

## 6. Web

- [x] 6.1 Share panel (moved to `web/packages/ui` from Files) with the count of photos others will not see and the note on later members, "Shared with me", leave; prove with component tests `share_screen_says_how_many_photos_are_not_shown` and `viewer_has_no_edit_actions`. Built in three PRs: the move (`SharePanel`, `sharing.ts`), "Shared with me" with the viewer's album and leave (`SharedAlbums.svelte`, `LeaveAlbum.svelte`, tests `shared-albums.test.ts`, `viewer-album.test.ts`), and "Share" on an owned album (`ShareAlbum.svelte`, test `share-album.test.ts`; panel variants `roles`, `links`, `everyone`, tested in `share-panel.test.ts`). "Share" is offered through `features.sharing` in `stube-photos/web/src/features.ts`, set to true on top of group 5. Not tried in a browser or against a server with sharing switched on.
- [x] 6.2 Update the `ui-components` skill for the shared panel.
- [x] 6.3 Fixes from the first try in a phone browser: the panel names accounts from the member list, a dialog keeps to the window's width, and "My albums" marks shared albums; prove with `names_accounts_from_the_member_list_and_the_rest_from_resolve`, `keeps_to_a_phones_width`, `a_shared_album_says_so_on_its_card` and `back_on_the_list_the_card_says_it_is_shared`.
- [x] 6.4 The household owners' list and delete of left-behind albums on the web; prove with `albums-left-behind.test.ts::a_household_owner_sees_the_albums_left_behind`, `nobody_else_is_asked_for_or_shown_them`, `delete_asks_first_and_says_what_stays` and `albums-left-behind.browser.test.ts::is_reached_asked_about_and_left_by_keyboard_and_fits`.
- [x] 6.5 Land on "Shared with me", show what others add to an open album, and ask before a share ends; prove with `a_member_with_no_album_of_their_own_starts_on_shared_with_me`, `shows_new_photos_by_itself`, `reads_again_when_the_window_gets_focus`, `asks_nothing_while_the_page_is_hidden`, `asks_before_removing_where_the_owner_wants_that`, `stop_sharing_asks_first` (web and app). The question also says who keeps the album: `somebody_the_household_share_still_covers_is_not_said_to_lose_the_album`, `says_when_they_can_no_longer_add`, `somebody_the_household_still_covers_is_not_said_to_lose_it`; and `a_failed_quiet_read_says_nothing_and_keeps_the_photos`.

## 7. Photos app

- [x] 7.1 The same in the Photos app; prove with widget tests of the same two names, and `album_share_test.dart::an_owner_is_offered_sharing` for sharing switched on with the guide text. Tell the owners of the album screens before changing their files.
- [x] 7.2 The share import screen names the audience of a shared album; prove with `album_audience_test.dart::names_who_sees_a_shared_album` (`photos-share-import` amendment A29).
- [x] 7.1b The household owners' list and delete of left-behind albums in the Albums tab, without a name for who left until core names former members; prove with `left_behind_albums_test.dart::a_household_owner_sees_the_albums_left_behind`, `nobody_else_sees_an_entry` and `delete_asks_first_and_ends_one_album`.
- [x] 7.1c My albums say which albums are shared, and Albums left behind name who left, from core's list of former members; prove with `shared_albums_test.dart::my_albums_say_which_ones_are_shared`, `left_behind_albums_test.dart::a_household_owner_sees_the_albums_left_behind` and `a_name_that_cannot_be_read_leaves_the_list_as_it_was`.
- [x] 7.3 Run the focused checks for what changed and the `verify` skill; all required CI checks pass.
