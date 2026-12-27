# Tasks

Requires: notifications-and-outbound groups 3, 15–19, 22, 32.

## 1. The notice

- [ ] 1.1 Declare `notify`, the kind `photos.album-photos` and the job `photos.album-notice`; enqueue it, deduplicated by album, in the transaction in which photos first appear in a shared album; prove with failing tests `album_notices::tests::first_appearance_in_a_shared_album_schedules_one_job`, `unshared_album_schedules_none`, `sharing_alone_schedules_none`
- [ ] 1.2 Wait out the quiet period, then count per recipient and send; prove with failing tests `waits_fifteen_quiet_minutes`, `sends_after_two_hours_of_adding`, `own_photos_are_not_counted`, `looked_since_is_not_told`, `removed_photos_are_not_counted`, `without_access_is_not_told`, `link_only_tells_nobody`, `one_adder_is_the_actor`, `stored_text_has_no_names`, `a_retried_job_tells_once`
- [ ] 1.3 Mark the visitor's notices read in the visit's transaction; prove with failing tests `album_visits::tests::a_recorded_visit_reads_the_notices`, `another_members_notice_stays_unread`
- [ ] 1.4 Turn `features.notifications` on and add the line to the Photos guide; prove with a web test that the tray opens the album from the notice, then run the `verify` skill

## 2. An album was shared with you

After group 1.

- [ ] 2.1 Add `actor` and `newly_viewing` to the `dev.stube.core.share.created` event data, computed in the share's transaction (additive); prove with failing tests `tests/sharing_events.rs::share_created_event_carries_actor_and_new_viewers`, `a_role_change_has_no_new_viewers`, `share_events_are_not_client_visible`
- [ ] 2.2 Declare the kind `photos.album-shared` and subscribe to `share.created` for albums; prove with failing tests `album_notices::tests::sharing_with_a_person_tells_them`, `sharing_with_the_household_tells_only_new_viewers`, `the_sharer_is_not_told`, `a_redelivered_share_tells_once`
