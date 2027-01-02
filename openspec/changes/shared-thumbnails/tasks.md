# Tasks

Each group is one pull request of less than about 500 changed lines, in this order. Each task names the failing test that proves it, written first.

## 1. Shared decoder pieces (scope `photos`)

The sandbox launcher and `stube-sandbox` are already shared. What Photos still holds alone moves to helper crates, so the core can use it. No behaviour changes; unblocks group 2.

- [ ] 1.1 Move the safe reading of decoder output into `stube-sandbox` and the header's pixel dimensions into a helper; prove with the moved tests and the existing Photos derive tests.

## 2. Thumbnail service (scope `core`)

Requires: shared-thumbnails group 1

- [ ] 2.1 The migration, the `thumbnails` capability and `request`, with module contract 1.20 and the `stube-module` skill; prove with `a_module_gets_no_preview_of_content_it_does_not_reference`, `another_household_has_no_preview` and `an_uploaded_copy_of_a_private_picture_looks_never_seen` (ready, pending and failed on the other side).
- [ ] 2.2 The job, the queue default and the decoder values passed in by the binary; prove with `a_preview_is_upright_and_has_no_metadata`, `one_file_and_content_is_decoded_once` and `missing_photos_values_fall_back_to_the_defaults`.
- [ ] 2.3 Bounds: unasked jobs, the pending cap, remembered failures and the disk reserve; prove with `a_job_nobody_waits_for_is_dropped`, `asking_for_10000_pictures_queues_at_most_200`, `one_accounts_pending_previews_do_not_cap_another`, `a_picture_over_the_limit_is_remembered_until_the_recipe_changes`, `a_timeout_is_tried_again_after_a_day`, `a_job_that_is_gone_is_queued_again`, `a_ready_preview_that_is_gone_is_made_again` and `a_full_disk_starts_nothing`.
- [ ] 2.4 `offer` and cleanup; prove with `an_offer_never_replaces_a_preview`, `an_offer_reaches_only_its_own_file`, `deleting_an_identical_file_keeps_the_others_preview` and `new_content_removes_the_old_preview`.

## 3. Photos hands over (scope `photos`)

Requires: shared-thumbnails group 2

- [x] 3.1 Offer each new picture's `thumb`; prove with `a_processed_picture_has_a_preview_without_decoding`.
- [x] 3.2 The backfill for existing previews; prove with `existing_thumbs_are_handed_over_and_photos_keeps_its_rows` and `a_missing_thumb_blob_is_skipped`.

## 4. Files route (scope `files`)

Requires: shared-thumbnails group 2

- [x] 4.1 The route with its documented parity exemption; prove with `a_viewer_gets_the_preview`, `without_view_the_preview_is_not_found`, `an_ended_share_ends_the_preview_even_with_an_etag`, `a_link_visitor_queues_nothing` and `a_video_has_no_preview`.
- [x] 4.2 Regenerate the OpenAPI document and the Dart client; prove with `make api-check`.

## 5. Files web (scope `files`)

Requires: shared-thumbnails group 4

- [x] 5.1 Previews in the list and grid for rows in view, with at most 12 pictures waiting; prove with `web/test/previews.test.ts` (only rows in view are asked, 60 new pictures ask about 12, top first, `Retry-After` is followed, a 429 pauses without an error, asking stops when a row leaves, the icon stays on failure, the object URL is released).
- [x] 5.2 Before and after pictures at 1440 and 390 pixels, day and evening, and the Files user guide; prove with `web/tests/browser/previews.test.ts`.
- [x] 5.3 Run the focused local checks and the `verify` skill, with a preview check added to it; every required CI check passes.

## 6. Storage that is away

Requires: shared-thumbnails group 5

- [x] 6.1 Remember no failure while storage is away, remember a lost file for a day, and keep finished previews while storage is away; prove with `a_lost_file_has_no_preview_and_is_not_tried_again_when_looked_at`, `a_lost_file_that_a_guest_asked_for_is_remembered`, `a_job_for_a_guest_leaves_nothing_behind_while_storage_is_away`, `storage_that_was_away_is_not_remembered_as_a_failed_preview` and `a_finished_preview_is_kept_while_storage_is_away`.

## 7. Pictures on screen first

Requires: shared-thumbnails group 6

- [x] 7.1 Make what is on screen before what was scrolled past, give an unwanted guest picture's place to a fresh one, and keep members out of the guests' line; prove with `a_picture_on_screen_is_made_before_those_scrolled_past`, `a_later_try_keeps_its_own_row`, `a_picture_asked_again_after_seconds_is_still_made`, `a_guests_turn_never_goes_to_a_member_or_the_other_way`, `a_fresh_picture_takes_the_place_of_the_one_unasked_longest`, `a_member_does_not_stand_in_the_guests_line` and `members_and_guests_asking_at_once_stay_within_their_caps`.
