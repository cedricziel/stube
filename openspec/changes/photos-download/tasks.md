# Tasks

One group, one PR, about 500 changed lines, in order. Each task names the failing test that proves it. Group 5 waits for the new Photos web frame (sidebar, toolbar, album cover) to be on main and does not touch `Root.svelte`, `Albums.svelte` or `AlbumDetail.svelte` before that.

## 1. One ZIP helper

- [x] 1.1 Move the streaming ZIP writer, the producer guard, the entry builder and the report of left-out items from `stube-files/src/archive.rs` into a helper crate of kind `helper`; Files behaves and tests as before; prove with the existing `archive::tests` and `tests/archive.rs` of `stube-files` unchanged, and `check-architecture.py`
- [x] 1.2 Number equal names (` (2)`, ` (3)` before the extension, case-insensitively), a Live Photo's still and clip together, and keep names unique against the report file; prove with the helper's `numbering::tests::equal_names_are_numbered_before_the_extension`, `::numbering_ignores_case`, `::a_pair_takes_one_number_for_both_names` and `::the_report_never_takes_a_used_name`; every name is made one safe component before it is numbered (no `/`, `\`, control character, never `.`, `..` or empty), proved by `::a_name_is_one_safe_component`, `::names_that_become_equal_once_safe_are_numbered` and `::a_pair_is_safe_too`, `::a_pairs_clip_is_a_safe_component_too`, `::a_numbered_name_is_never_a_dot_name` and `::a_pair_compares_extensions_the_way_names_are_compared`

## 2. The download address

- [x] 2.1 A token store in memory: 32 random bytes, 60 seconds after it was made, any number of starts, bound to account and session, at most 8 for an account; prove with `download_address::tests::a_token_works_more_than_once`, `::a_token_expires_after_a_minute`, `::a_running_download_outlives_the_deadline`, `::another_session_gets_nothing`, `::the_ninth_token_drops_the_oldest` and `::a_restart_forgets_every_token`

## 3. Asking

- [x] 3.1 `POST /downloads` takes 1 to 500 assets or an album, refuses links, answers items, bytes, name and the address; prove with `downloads::tests::a_selection_answers_items_and_bytes`, `::an_album_counts_a_live_photo_once_and_sizes_its_clip`, `::an_album_answers_what_the_viewer_sees`, `::more_than_500_is_refused`, `::a_link_is_refused`, `::an_unseen_album_is_404` and `::names_of_albums_are_cleaned`
- [x] 3.2 Regenerate the OpenAPI document and the Dart client (`make api-client`)

## 4. Streaming

- [x] 4.1 `GET /downloads/{token}` streams the ZIP (ZIP64 only where a field needs it, change `zip-unpack-compat`) with each photo checked before its bytes are read, names by who holds the photo, numbering, capture times; prove with `download_stream::tests::a_member_gets_their_originals_in_one_zip`, `::an_album_viewer_gets_date_time_names`, `::equal_names_are_numbered`, `::an_entry_name_is_one_safe_component`, `::another_session_cannot_use_the_address` and `::a_link_is_refused_the_stream`
- [x] 4.2 Live Photos bring their clip, numbered together with it; a clip that may not be read is left out silently; prove with `download_stream::tests::a_live_photo_brings_both_parts`, `::two_live_photos_with_one_stem_share_numbers` and `::an_unreadable_clip_leaves_no_trace`, which compares a still with an unreadable clip to a still without a clip for a selection of one, a larger selection and an album, in the ZIP, the answer and the report, `::a_clip_gives_a_viewer_nothing_of_the_owners_file_name` (a clip keeps an extension only when it is plainly one, for the owner too), `::a_clip_keeps_no_suffix_for_someone_who_holds_only_the_still` and `::only_the_clip_the_plan_named_is_written` and `::a_clip_that_goes_away_is_counted_as_a_photo`
- [x] 4.3 What is no longer there is left out and said in plain words, without names; prove with `download_stream::tests::a_photo_removed_meanwhile_is_left_out_and_counted` (the report is counts only and takes a free name), `::the_report_is_absent_when_nothing_is_missing` and `::a_read_that_fails_half_way_ends_the_stream_with_an_error`

## 5. Web and guide

- [x] 5.1 **Download** for a selection and for an album: it asks, says what is coming ("223 items, 1.8 GB"), opens the address as a native download, says "try again" when the address is gone, and downloads one selected photo as the file itself; prove with `web/tests/download.test.ts::downloads_a_selection_as_one_zip`, `::downloads_an_album_as_one_zip`, `::says_what_is_coming`, `::says_there_is_nothing_when_the_plan_is_empty`, `::one_photo_downloads_itself`, `::asks_again_when_the_address_is_gone`, `::one_live_photo_downloads_as_today`, `::the_selection_decides_not_what_is_loaded`, `::one_selected_photo_that_is_not_loaded_goes_as_a_zip`, `::an_album_that_shows_no_photos_offers_no_download`, `::the_hub_offers_no_download_for_an_album` and `::the_hub_offers_no_download_for_a_selection`, and `web/tests/browser/download.browser.test.ts` at 320, 414 and 1280 px (including `::the_note_moves_no_button_in_the_selection_bar` and `::the_note_moves_no_button_in_the_album_header`); Day and Evening captures on `pr-evidence`; a manual check that the download starts from the tap in a phone-size browser (iOS Safari or Android Chrome), although a request comes first, recorded in the PR
- [x] 5.2 The user guide says how to download a selection or an album, that originals keep their location, and what `_stube-skipped.txt` means; prove with the guide's pins in `web/tests/download-guide.test.ts`
