# Tasks

One group, one PR, about 500 changed lines, in order. Nobody can be given the role until group 4, so groups 1 to 3 are unreachable until then; their tests write the `contributor` tuple directly. Every group starts after `photos-family-albums` groups 1 to 5 are on main.

## 1. Each photo follows the person who added it

- [x] 1.1 Migration: add `added_by` to the key of `album_items` and index it; prove with `migrations::tests::two_people_can_hold_the_same_photo_in_an_album`.
- [x] 1.2 Declare the members-only `contributor` relation and the `add` permission; judge each row by its adder in the curation check; prove with `curation::tests::contributed_photo_needs_the_contributors_right`, `photo_is_hidden_while_its_adder_cannot_view`, `viewer_again_keeps_their_photos` and `identical_photos_are_granted_once`.
- [x] 1.3 Recheck the albums a person added to on membership changes, and delete their rows with their account; prove with `members::tests::leaver_photos_are_hidden_and_return` and `deleted_contributor_leaves_no_row`.
- [x] 1.4 Keep other people's photos in a left-behind album; prove with `members::tests::left_behind_album_keeps_contributed_photos`.
- [x] 1.5 Hand each adder's row on when a copy leaves; prove with `album_items::tests::each_adder_keeps_their_row_when_a_copy_leaves`.
- [x] 1.6 Store the adder's own row for a photo the album already shows, answer `already-present`, and tell nothing about a copy it does not show; prove with `album_items::tests::a_visible_copy_is_stored_and_answers_already_present` and `unseen_copy_is_not_revealed`.

## 2. Adding and removing

- [x] 2.1 Add by `add`, with `forbidden` for a photo a contributor may not pass on, the `already-present` rule and the left-behind refusal; prove with `album_items::tests::contributor_adds_own_photo`, `viewer_add_is_forbidden`, `view_only_photo_is_skipped` and `left_behind_album_takes_no_photo`.
- [x] 2.2 Removal of one's own rows, and of any photo by the owner; prove with `album_items::tests::contributor_cannot_remove_others_photos`, `owner_removes_every_copy` and `viewer_again_removes_their_own`.
- [x] 2.3 Answer an asset that several people hold once in the list, its pages, the count, the cover and the size limit, and hand a removed photo to the row that stays without a gap; prove with `album_items::tests::a_photo_two_people_hold_is_read_once` and `an_identical_photo_takes_over_without_a_gap`.

## 3. Reading

- [x] 3.1 One read for owner, contributor and viewer, with `added_by`, `role: contributor` and each adder's count of photos not shown, over REST and MCP; prove with `albums::tests::everyone_sees_contributed_photos_with_their_adder`, `contributor_sees_what_they_added_and_hold`, `rest_and_mcp_agree_for_a_contributor` and the existing `own_copy_changes_nothing`.
- [x] 3.2 A removal takes the pairing lock only for an album that is shared or has more than one adder, since a curation check can hold it for a whole album; prove with `album_items::tests::only_a_shared_album_removal_waits_for_pairing`.

## 4. The role can be given

- [x] 4.0 Give who may add the album read's `audience`; prove with `albums::tests::only_those_who_may_add_learn_the_audience`; the cover stays the same in the list and the opened album (`chosen_cover_is_the_same_in_the_list_and_the_opened_album`).
- [x] 4.1 Add the `contributor` share role; prove with `tests/photos_albums.rs::contributor_adds_and_takes_back`, `role_changes_without_a_new_share` and `contributor_cannot_rename_delete_or_share`.
- [x] 4.2 Regenerate the OpenAPI document and the Dart client (`make api-client`).

## 5. Web: the owner chooses

- [x] 5.1 The shared share panel changes a share's role on its row, keeping expiry and audience, and says when the household share gives more; albums offer "Can view" and "Can view and add"; prove with `share-panel.test.ts::changes_a_role_without_removing_the_share`, `says_when_the_household_gives_more`, `keeps_the_expiry_when_the_role_changes` and `share-album.test.ts::offers_view_and_add`. Update the `ui-components` skill.

## 6. Web: adding

- [x] 6.1 "Add photos" in a shared album and shared albums in the "Add to album" picker for those who may add, naming the audience, saying that more people can be added later and that location goes with originals; prove with `contributor-album.test.ts::contributor_adds_photos`, `the_add_screen_names_who_sees_them` and `album-picker-shared.test.ts::picker_lists_albums_one_may_add_to`.
- [x] 6.2 Who added each photo, removal of one's own, the owner's removal of any, and the warning on leaving; prove with `contributor-album.test.ts::removes_only_own_photos`, `names_who_added_a_photo` and `leaving_says_what_others_lose`.

## 7. Photos app: the owner chooses

- [x] 7.1 Choose and change the role in the share screen, and say when the household share gives a person more; prove with widget tests `album_share_view_test.dart::changes_who_may_add` and `says_when_the_household_gives_more`. Update the guide.
- [x] 7.2 Change a role through `PATCH /shares/{id}` with the share's `etag`, sharing again only on a server that lists none, and say when the share was removed or changed meanwhile (issue #1588); prove with `album_share_view_test.dart::a_role_change_names_the_version_it_read`, `a_role_change_for_a_removed_share_brings_nothing_back`, `a_role_change_over_another_asks_to_choose_again` and `a_role_change_keeps_expiry_and_audience_and_revives_nothing`.

## 8. Photos app: adding

- [x] 8.1 Add from a shared album and from the picker, naming the audience and saying that more people can be added later; prove with `shared_album_add_test.dart::contributor_adds_photos`, `the_add_screen_names_who_sees_them` and `picker_lists_albums_one_may_add_to`.
- [x] 8.2 Who added each photo, removal and the warning on leaving; prove with `shared_album_add_test.dart::removes_only_own_photos` and `names_who_added_a_photo`.
- [x] 8.3 Run the focused checks for what changed and the `verify` skill; all required CI checks pass.

## 9. The cover may be any photo of the album

- [x] 9.1 Let the owner choose a photo someone else added, say `cover_chosen` in the album detail, and clear the choice when an account deletion takes the photo; prove with `album_edit::tests::owner_chooses_a_photo_someone_else_added`, `a_chosen_cover_out_of_sight_is_not_named_and_returns_with_the_photo`, `a_choice_made_while_the_old_one_is_out_of_sight_replaces_it`, `a_chosen_cover_that_is_gone_for_good_is_cleared` and `members::tests::a_deleted_account_clears_a_cover_it_had_added`.
