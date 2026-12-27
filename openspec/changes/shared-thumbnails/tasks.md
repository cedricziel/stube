# Tasks

Each group is one pull request of less than about 500 changed lines, in this order. Each task names the failing test that proves it, written first.

## 1. Shared decoder pieces (scope `photos`)

The sandbox launcher and `stube-sandbox` are already shared. What Photos still holds alone moves to helper crates, so the core can use it. No behaviour changes; unblocks group 2.

- [ ] 1.1 Move the safe reading of decoder output into `stube-sandbox` and the header's pixel dimensions into a helper; prove with the moved tests and the existing Photos derive tests.

## 2. Thumbnail service (scope `core`)

Requires: shared-thumbnails group 1

- [ ] 2.1 The migration, the `thumbnails` capability and `request`, with module contract 1.20 and the `stube-module` skill; prove with `a_module_gets_no_preview_of_content_it_does_not_reference`, `another_household_has_no_preview` and `an_uploaded_copy_of_a_private_picture_looks_never_seen` (ready, pending and failed on the other side).
- [ ] 2.2 The job, the queue default and the decoder values passed in by the binary; prove with `a_preview_is_upright_and_has_no_metadata`, `one_file_and_content_is_decoded_once` and `missing_photos_values_fall_back_to_the_defaults`.
- [ ] 2.3 Bounds: unasked jobs, the pending cap, remembered failures and the disk reserve; prove with `a_job_nobody_waits_for_is_dropped`, `asking_for_10000_pictures_queues_at_most_200`, `one_accounts_pending_previews_do_not_cap_another`, `a_broken_picture_is_decoded_once_until_the_recipe_changes`, `a_timeout_is_tried_again_after_a_day`, `a_pending_preview_without_a_job_is_queued_again_after_a_restart`, `a_ready_preview_with_a_lost_blob_is_made_again` and `a_full_disk_starts_nothing`.
- [ ] 2.4 `offer` and cleanup; prove with `an_offer_never_replaces_a_preview`, `an_offer_reaches_only_its_own_file`, `deleting_an_identical_file_keeps_the_others_preview` and `new_content_removes_the_old_preview`.

## 3. Photos hands over (scope `photos`)

Requires: shared-thumbnails group 2

- [ ] 3.1 Offer each new picture's `thumb`; prove with `a_processed_picture_has_a_preview_without_decoding`.
- [ ] 3.2 The household job for existing previews; prove with `old_thumbs_are_offered_in_batches_and_resume`, `a_missing_thumb_blob_is_skipped` and `the_handover_changes_no_photos_row`.

## 4. Files route (scope `files`)

Requires: shared-thumbnails group 2

- [ ] 4.1 The route with its `ParityExemption`; prove with `a_viewer_gets_the_preview`, `without_view_the_preview_is_not_found`, `an_ended_share_ends_the_preview_even_with_an_etag`, `a_link_visitor_queues_nothing` and `a_video_has_no_preview`.
- [ ] 4.2 Regenerate the OpenAPI document and the Dart client; prove with `make api-check`.

## 5. Files web (scope `files`)

Requires: shared-thumbnails group 4

- [ ] 5.1 Previews in the list and grid for rows in view, with at most 12 pictures waiting; prove with `web/test/previews.test.ts` (only rows in view are asked, 60 new pictures ask about 12, top first, `Retry-After` is followed, a 429 pauses without an error, asking stops when a row leaves, the icon stays on failure, the object URL is released).
- [ ] 5.2 Before and after pictures at 1440 and 390 pixels, day and evening, and the Files user guide; prove with `web/tests/browser/previews.test.ts`.
- [ ] 5.3 Run the focused local checks and the `verify` skill, with a preview check added to it; every required CI check passes.
