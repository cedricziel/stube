# Tasks

## 1. The server knows what is new (scope `photos`)

- [x] 1.1 Keep when each person last looked (`album_visits`, forced RLS) and answer `never_opened` and `new_count` on the album list; prove with `albums::tests::a_shared_album_is_new_until_opened_and_then_counts_what_others_add`, `a_photo_removed_hidden_or_trashed_before_looking_does_not_count`, `the_count_stops_at_a_hundred` and `migrations::tests::photos_tables_enforce_tenant_rls`. Count from when the album first passed a photo on, not from when it was added; prove with `a_photo_shown_only_after_the_look_counts` and `a_seen_photo_passed_on_again_is_not_new`.
- [x] 1.2 `POST /albums/{id}/seen` with the album's `read_at`; forget a visit when access or the account ends; prove with `albums::tests::looking_never_moves_back_or_into_the_future`, `only_who_can_view_an_album_marks_it`, `an_album_shared_again_is_new_again`, `albums_rest::tests::seen_is_recorded_for_a_viewer_of_the_album_only` and `members::tests::deleted_contributor_leaves_no_row`.

## 2. The web shows it (scope `photos`)

Requires: photos-album-new-markers group 1

- [x] 2.1 Mark albums in "My albums" and "Shared with me", count the new ones on the latter's switch, and mark an album seen once its photos are shown; prove with the module's web tests.
- [x] 2.2 Keep an open window current on return and every 30 or 60 s, one check at a time for the app; prove with `fresh.test.ts`, `refresh.test.ts` and `album-photos-refresh.test.ts`.
- [x] 2.3 Mark the member's own albums in the sidebar, and count the albums with something new on the "My albums" switch and the section bar; prove with `the_sidebar_says_how_many_are_new_on_your_own_album_and_keeps_the_order`, `the_my_albums_switch_counts_your_albums_with_something_new_beyond_the_loaded_page`, `seeing_your_album_takes_it_out_of_the_switch_count` and `the_albums_entry_says_how_many_albums_have_something_new`
- [x] 2.4 Mark the new photos inside an album and say their number in its header for the length of a visit; prove with `albums::tests::an_album_marks_as_many_photos_as_the_list_counts`, `a_visit_keeps_its_marks_after_the_album_is_seen`, `a_new_since_that_is_no_past_time_is_refused`, `album-new-inside.test.ts` and `album-header-phone.browser.test.ts`.

## 3. The apps show it (scope `app-photos`)

Requires: photos-album-new-markers group 1

- [x] 3.1 The same in the Photos app and Hub; prove with widget tests in `clients/apps/photos` (`album_new_marks_test.dart`) and `stube_photos` (`photos_native_module_test.dart`).
- [x] 3.2 Mark new photos inside an album in both apps and read its detail once; prove with `album_new_marks_test.dart`.
