# Tasks

One server PR, commit scope `photos`. Each task names the failing test that proves it, written first. The spec amendment is the first commit.

## 1. Core: a type added by an upgrade

- [x] 1.1 `core.search-versions` indexes a type it never recorded when the household has none of its documents and the source pages at least one, and still starts none when the source pages nothing; prove with `versions::tests::a_type_added_by_an_upgrade_is_indexed_once_for_a_household_that_has_its_objects` and the existing `versions::tests` for a household without objects.
- [x] 1.2 A source that fails leaves its type unrecorded and holds back no other type; prove with `versions::tests::a_source_that_fails_does_not_hold_back_the_other_types`.

## 2. Photos: the album source

- [x] 2.1 The source `photos/album` (`view`, version 1) builds a document from the title and the description only and pages one household's albums by id; prove with `album_search::tests::an_album_is_indexed_by_its_title_and_description_and_nothing_else` and `album_search::tests::the_source_pages_the_albums_of_one_household_in_id_order`.
- [x] 2.2 Create, edit and delete queue the document or its removal in the write's transaction, and an index that refuses fails the write whole; prove with `album_search::tests::a_rename_queues_the_new_title_at_the_new_revision`, `a_delete_queues_the_removal_above_every_revision_the_album_had` and `an_index_that_refuses_the_document_fails_the_create_whole`; every other album delete path (account deletion, ending a left-behind album) passes `album_delete::delete_row`, covered by `members::tests::deleted_account_takes_its_albums` and `members::tests::household_owner_lists_and_deletes_without_photos`.
- [x] 2.3 Through the real server: owner and sharee find it, others and guests do not, sharing and unsharing show at once, a rename moves and a delete ends the hit, a household share reaches every member, a viewer keeps finding an album its owner left behind, and albums made before the source are found by the versions job alone; prove with `photos_album_search::a_member_finds_their_album_by_title_and_description_and_nobody_else_does`, `sharing_and_unsharing_show_at_once_without_a_reindex`, `an_album_shared_with_the_household_is_found_by_every_member`, `a_rename_moves_the_hit_and_a_delete_ends_it`, `a_viewer_still_finds_an_album_its_owner_left_behind`, `albums_made_before_the_source_existed_are_found_without_anyone_acting` and `a_hit_names_the_album_and_nothing_of_its_photos_or_people`.
- [x] 2.4 The type declares document version 2 from the start, so an album made before the job's first run (a document and no record counts as version 1) does not hide the older ones; prove with `photos_album_search::an_album_made_before_the_first_run_does_not_hide_the_older_ones`.
- [x] 2.5 `docs/photos-online-search.md` says albums are found by name and description; prove with `photos_search_docs_test.dart`.

## 3. Web: the launcher shows albums

- [x] 3.1 The web launcher asks for albums on their own, so photos cannot crowd them out, and shows a matching album first under **Albums** as its title and "Album"; one Enter or click opens it through its deep link; a failing album request leaves the other results; an album is never shown twice. Prove with `launcher.test.ts` (browser): `one_request_after_fast_typing`, `shows_matching_albums_first_as_title_and_album_and_opens_one_in_one_step`, `an_album_in_the_general_results_is_shown_once` and `a_failing_album_request_keeps_the_other_results`.
