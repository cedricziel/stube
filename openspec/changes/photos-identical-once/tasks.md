# Tasks

One PR per group, in order.

## 1. The timeline stays fast with Live Photos (scope `photos`)

Unblocks turning on `live_photos_pairing` for a real library.

- [x] 1.1 Make the withheld-clip condition cost one lookup per clip, in the bucket list, bucket contents and albums that share it, with unchanged results; prove with `timeline::tests::withheld_clips_do_not_scan_the_visible_ids_each` (50 000 rows, a 15 s statement timeout, with and without statistics and with a generic plan) and the existing clip tests.

## 2. The timeline shows each photo once (scope `photos`)

- [x] 2.1 Group the visible set by key and pick the shown copy; prove with `timeline::tests::identical_assets_count_once`, `identical_live_photos_collapse_as_a_pair`, `a_later_copy_keeps_the_shown_one`, `a_failed_copy_is_not_shown`, `another_members_copy_changes_nothing`, `an_unshared_copy_leaves_the_own_one`, `a_withheld_clip_hides_no_identical_video`, and `copies::tests::code_and_sql_agree_on_whether_a_pair_holds`.
- [x] 2.2 List the group's flags and include them in the bucket etag; prove with `timeline::tests::any_copy_archived_archives_the_photo`.
- [x] 2.3 Cache the grouping with the bucket fingerprint and record the measured cost of the shipped queries at 100 000 assets in design "Cost".

## 3. Changes apply to the photo (scope `photos`)

- [x] 3.1 Write state to every held copy; prove with `state::tests::unarchive_clears_every_copy`, `invisible_copies_are_not_written`, `only_the_same_pair_is_written`, `the_tool_writes_every_copy_too`; `retried_state_replays` covers the retried request.
- [x] 3.2 Lookup answers by group; prove with `lookup::tests::hidden_copy_hides_the_hash`, `lookup_answers_the_listed_copy`.

## 4. Albums show each photo once (scope `photos`)

- [x] 4.1 Collapse album listing, count and cover; prove with `album_listing::tests::identical_items_count_once`.
- [x] 4.2 Add and remove act on every held copy; prove with `album_items::tests::add_holds_every_copy`, `add_of_a_held_photo_writes_nothing_for_a_new_copy`, `add_of_every_copy_grants_nobody_access`, `remove_drops_every_copy`, `non_owner_is_not_found`.
- [x] 4.3 A Live Photo the caller only sees stays a pair when its copies are found; prove with `state::tests::a_shared_live_photo_is_not_a_plain_photo`.

## 5. A remaining copy keeps flags and albums (scope `photos`)

Lands before the feature is announced. Needs groups 3 and 4.

- [x] 5.1 Hand flags to same-space twins before a copy is trashed, deleted or re-versioned; prove with `lifecycle::tests::a_trashed_folder_hands_flags_to_the_remaining_copy`, `purge_keeps_them`, `restore_makes_no_double`, `another_space_gets_nothing`, `new_content_hands_over`, `a_purge_after_the_trash_undoes_no_later_change`.
- [x] 5.2 Hand album rows on under the add check; prove with `lifecycle::tests::a_twin_takes_the_album_place`, `an_unheld_twin_takes_none`.
- [x] 5.3 Ask core about many objects at once; prove with `batch::tests::answers_as_check_does_object_by_object`, `a_removed_object_answers_as_check_removed_does`, and hand over in sets with `lifecycle::tests::the_earliest_of_the_leaving_copies_keeps_its_time`, `a_large_hand_over_is_split_into_events`.
- [x] 5.4 Hand on only what is still held, one successor per album and content; prove with `lifecycle::tests::a_revoked_copy_brings_nothing_back`, `a_file_removed_untrashed_hands_over`, `many_twins_take_one_place_and_hand_it_on`, `a_copy_already_in_the_album_takes_over`, `album_items::tests::a_trashed_photo_takes_no_room`.

## 6. Search shows each photo once (scope `photos`)

- [x] 6.1 Leave out a copy whose older held twin has the same searchable text; prove with `summaries::tests::a_twin_is_left_out`, `a_differently_named_copy_stays`, `another_members_copy_changes_nothing`.
- [ ] 6.2 Run the `verify` skill; every applicable required CI check passes.
