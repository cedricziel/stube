# Tasks

One client PR, commit scope `app-photos`, based on `photos-search-albums`. Each task names the failing test that proves it, written first. The spec is the first commit.

## 1. The client asks for albums

- [x] 1.1 `photosAlbumSearchSupported` is true only when the confirmed `search` capability lists `photos/album`, and `PhotosSearchClient.searchAlbums` sends `type=photos/album`, trims, refuses a blank query, throws stale like `search`, and returns the module-local album ids and titles; prove with `photos_search_client_test` cases `album_search_needs_the_album_source`, `album_search_sends_the_album_type_and_returns_local_ids` and `album_search_drops_a_stale_answer`.

## 2. Rows from the album routes

- [x] 2.1 `PhotosSearchAlbumsController` turns hits into rows from the person's own and shared lists (count, cover, sharer), drops a hit in neither list, reads the lists once per screen and again only for a hit it has not seen, and keeps a failed lookup from showing anything; prove with `photos_search_albums_controller_test` cases `a_hit_becomes_a_row_with_count_cover_and_sharer`, `a_hit_in_neither_list_is_not_shown`, `the_lists_are_read_once_for_many_queries`, `a_failed_part_shows_no_albums`.
- [x] 2.2 An older answer never replaces a newer one, and clearing the query clears the rows; prove with `a_late_answer_for_an_older_query_is_dropped` and `clearing_the_query_clears_the_rows`.

## 3. The row

- [x] 3.1 `PhotosAlbumRow` is at least 56 dp high with 20 dp side margins, a 56 dp cover with 4 dp radius, one-line ellipsised title and a count and sharer line, reads as one button with title, count and sharer, and fits 320 dp wide at 2x text; prove with `photos_album_row_test` cases `a_row_reads_as_one_button`, `a_row_is_never_shorter_than_56_dp`, `a_long_title_fits_320_dp_at_double_text`.
- [x] 3.2 `PhotosAlbumCover` shows the loaded cover, else the photo icon on the sunken surface, and never an image after its load was refused; prove with `photos_album_cover_test` cases `no_cover_shows_the_photo_icon` and `a_refused_cover_shows_the_photo_icon`.

## 4. The group in the search screen

- [x] 4.1 Up to three rows above the photo grid, `Show all albums (N)` expands in place, no group without rows; prove with `photos_search_albums_test` cases `three_rows_then_show_all`, `no_group_without_albums`.
- [x] 4.2 A tap opens the album and Back keeps the query and scroll position; the albums part failing keeps the photos; a server without the source sends no albums request; prove with `an_album_opens_and_back_keeps_the_results`, `a_failed_albums_part_keeps_the_photos` and `a_server_without_the_album_source_asks_for_no_albums`.

## 5. Evidence and guide

- [x] 5.1 `docs/photos-online-search.md` says the phone shows albums above the photos; prove with `photos_search_docs_test.dart`. Screenshots (Day, Evening, 320 dp at 2x) are in the PR.
