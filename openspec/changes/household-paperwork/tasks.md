# Tasks

One group is one pull request, at most about 500 changed lines with its tests, scope `files`. Sizes are estimates without generated files. Each task starts with the failing tests it names. All letters, names and amounts are synthetic. Every group runs its focused checks and the `verify` skill, and passes every applicable required CI check.

## 1. Photograph a letter and find it by a word

About 450 lines. A member adds a letter of one or more pages on the web or in Hub, and finds it by a printed word when the server has read it.

- [x] 1.1 Put pictures into one PDF; prove with `web/test/letter-pdf.test.ts` `each_picture_is_a_page_in_order`, `a_jpeg_keeps_its_picture_data`, `the_place_and_camera_are_left_out` (searches the bytes of the finished PDF for values planted in EXIF, XMP, IPTC, maker data, a comment, an embedded small picture and a second picture after the first), `the_colour_profile_stays`, `the_pdf_names_no_person_or_device`, `a_turned_picture_makes_a_turned_page` and `a_picture_that_cannot_be_read_is_named_and_the_others_stay`.
- [x] 1.2 **Add paperwork** with pages, name and folder, and who can see it; prove with `web/test/add-paperwork.test.ts` `the_first_letter_makes_the_folder_in_home`, `pages_can_be_moved_and_removed`, `a_folder_without_edit_cannot_be_chosen`, `a_shared_folder_says_who_sees_it`, `it_says_that_the_photos_stay_and_place_data_goes`, `a_retry_after_a_lost_answer_makes_one_file` and an axe check.
- [x] 1.3 The server reads such a PDF, and only the right people find it; prove through the real server with `files_scan_search::a_photographed_letter_is_found_by_its_word_and_not_by_another_member`, and with `tests/scan_text.rs::real_photographed_pages_give_their_words`, which records the words found on straight, shaded and skewed pages.
- [ ] 1.4 The camera sentence in Hub's iOS project and the same steps at phone width; prove with the compact Files host test `a_letter_is_added_on_a_phone` and a check of `Info.plist`. Check the camera on a simulator or device, and record what stays open in #1831.
- [x] 1.5 The guide, with a picture from synthetic data: phone scanner, photo, and when to use **Private bills**.

## 2. Say who sent it, when and how much

About 490 lines. Requires: household-paperwork group 1 ("Photograph a letter and find it by a word"). A member writes and corrects supplier, date and amount, and finds the file by them.

- [x] 2.1 The migration and the service; prove with a new `server/crates/stube-files/tests/paperwork.rs`: `an_amount_is_kept_to_the_cent`, `an_amount_needs_a_currency`, `a_stale_version_changes_nothing`, `a_retry_changes_nothing_more`, `rename_move_edit_and_restore_keep_the_values`, `a_copy_starts_without_them`, `a_mounted_file_is_refused`, and `purge_modules`.
- [x] 2.2 REST and MCP from that service, and the values in listings; prove through the real server with a new `server/crates/stube/tests/paperwork.rs`: `paperwork_rest_mcp_parity`, `a_viewer_reads_and_cannot_change`, `another_member_gets_not_found`, `a_guest_with_the_file_is_a_viewer`, `a_share_link_gets_no_values`, `an_assistant_asks_before_it_changes_the_values` and `the_log_and_events_hold_no_value`. Run `make api-client`.
- [x] 2.3 Search finds the values; prove with `supplier_date_and_amount_find_the_file`, `a_corrected_supplier_replaces_the_old_one`, `a_bill_with_the_longest_text_is_still_found` and `ending_the_share_ends_the_match`.
- [x] 2.4 The form in **Add paperwork** and in Details, on the web and in Hub; prove with `web/test/paperwork-form.test.ts` `an_amount_is_read_as_people_write_it`, `a_viewer_sees_no_edit`, `someone_else_changed_it_first`, an axe check, and the compact Files host test `values_are_corrected_on_a_phone`. Update the guide.
- [x] 2.5 **Undo** after **Remove from paperwork**, and **Try again** when a letter was saved without its values or its mark; prove with `web/test/paperwork-form.test.ts` `undo_brings_the_values_back` and `undo_overwrites_nobody`, and `web/test/add-paperwork.test.ts` `a_letter_that_was_not_marked_says_so_and_can_be_tried_again` and `trying_again_overwrites_nobody`.

## 3. See all paperwork, and take the list out

About 450 lines. Requires: household-paperwork group 2 ("Say who sent it, when and how much"). A member sees the bills of a year in one place, whatever folder they are in.

- [x] 3.1 The facets; prove with `server/crates/stube/tests/paperwork.rs` `paperwork_is_listed_by_year`, `another_members_paperwork_is_not_listed_or_counted` and `removed_paperwork_leaves_the_list_and_keeps_the_file`.
- [x] 3.2 The place **Paperwork** with the year, words, paging, empty and failed states; prove with `web/test/paperwork.test.ts` `lists_supplier_date_and_amount`, `the_year_and_the_words_narrow_it`, `a_letter_just_added_is_first_at_once`, `a_failed_list_can_be_retried`, an axe check, and the compact Files host test `paperwork_is_listed_on_a_phone`.
- [x] 3.3 **Download list**; prove with `the_table_holds_what_is_shown_on_every_page` and `a_cell_that_looks_like_a_formula_is_text`. Update the guide with a picture.
- [x] 3.3a Write the amounts as the language of the page does, so that a German spreadsheet reads numbers (#3318); prove with `a_german_table_opens_in_a_german_spreadsheet`.
- [x] 3.4 **Download list** in Hub on iPhone and Android through optional `ctx.objects.saveText` (web contract 1.6.0, additive); prove with `object_saver_test.dart` `a_table_is_saved_byte_for_byte`, `a_page_name_never_chooses_a_folder_or_type`, `a_table_over_the_limit_opens_no_dialog`, `a_cancelled_table_leaves_no_copy`, `a_household_switch_opens_no_dialog`, `module_web_view_host_test.dart` `only_csv_text_is_accepted`, `a_large_table_is_answered_not_dropped`, `other_messages_keep_their_limit`, `a_table_and_a_file_share_one_save`, `objects_save_still_takes_only_an_id`, refusal before mount or without a handler, `host.test.ts` `save_text_is_absent_without_the_capability`, `the_tap_is_checked_before_the_text_is_made`, `a_failed_text_sends_nothing`, `too_large_never_leaves_the_page`, `paperwork.test.ts` `hub_saves_the_same_table_as_the_browser`, `an_older_hub_keeps_the_hint`, `cancelling_says_nothing`, `a_failed_save_says_so`, `a double tap saves once`, `files_tab_test.dart` `hub_saves_the_paperwork_table`, `hub_on_a_mac_does_not_offer_it`, and the Chromium `files-paperwork.test.ts` save and 1.5.0-host runs. Update the guide and redraw the list picture.

## 4. Suggested supplier, date and amount

About 350 lines. Requires: household-paperwork group 2 ("Say who sent it, when and how much"). A member checks three values instead of typing them.

- [x] 4.1 The rules; prove with unit tests over ten synthetic letters in German and English: `the_total_wins_over_other_amounts`, `the_invoice_date_wins_over_other_dates`, `a_future_date_is_not_suggested`, `a_known_supplier_is_recognized` and `a_school_letter_has_no_amount`. Record how many of the thirty values are right.
- [x] 4.2 `suggested` in REST and MCP; prove with `server/crates/stube/tests/paperwork_suggest.rs` `suggestions_rest_mcp_parity`, `a_supplier_that_only_someone_else_has_is_not_suggested`, `a_member_who_left_gives_no_sender_and_gets_none`, `without_view_nothing_is_suggested`, `no_suggestion_while_reading_is_off` and `the_log_holds_no_suggestion`. Amend `files-search-scans`. Run `make api-client`.
- [x] 4.3 Suggestions in the form; prove with `web/test/paperwork-form.test.ts` `a_suggestion_is_marked_and_not_saved_alone`, `a_saved_value_is_never_replaced` and `the_form_works_without_suggestions`. Update the guide.

## 5. Find office documents by their words

About 350 lines. Requires: files-open-known-types group 5 ("The text of letters through REST and MCP"). A member finds a contract or a table that was written in an office program.

- [x] 5.1 The job reads them with the reader that exists; prove with `stube-files/tests/pdf_text.rs` `an_office_document_gives_its_words`, `a_protected_or_broken_one_keeps_its_name`, `a_zip_bomb_stops_at_the_limit`, `a_better_reader_reads_office_documents_again_and_no_pdf` and `nothing_of_the_document_reaches_the_log`. DOCX and ODT first; `files-open-known-types` task 7.1 adds spreadsheets and presentations to the same lists.
- [x] 5.2 Only the right people find it; prove through the real server with a new `server/crates/stube/tests/files_office_search.rs`: `the_owner_and_a_sharee_find_it_and_a_third_member_does_not`, `another_households_copy_of_the_same_letter_is_not_found`, `rest_and_mcp_find_the_same_document`, `an_edit_replaces_the_words` and `a_letter_that_cannot_be_read_does_not_hold_up_the_others`.
- [x] 5.3 Tick task 3.1 of `files-search-pdf-text`, and say in the search guide which types are read.
- [x] 5.4 Record the outcome of the whole change on the web and in Hub in #1831.

## 6. Letters without details, in search

About 100 lines. Requires: household-paperwork group 3 ("See all paperwork, and take the list out"). An assistant, and then the list, can say which letters nobody described yet.

- [x] 6.1 The facet `paperwork_details=none`; prove with `server/crates/stube/tests/paperwork.rs` `letters_without_details_are_listed_until_one_is_saved` and `letters_without_details_show_only_to_people_who_may_see_them`.
- [x] 6.2 Letters from before the update get it once, by themselves; prove with `letters_from_before_the_update_are_listed_without_anyone_acting` and `the_document_versions_are_raised_only_where_needed`.
- [x] 6.3 The rebuild gives way to what people change; prove with `stube-search` `a_rebuild_gives_way_to_what_people_change`. Amend `search-source-versions`.
- [x] 6.4 Measure the rebuild for 10,000 files, and how long a new file waits to be found meanwhile. Record both in D4.

## 7. Describe one letter after the other

About 300 lines. Requires: household-paperwork group 6 ("Letters without details, in search"). A member opens the letters without details from the list and fills them in, one after the other.

- [x] 7.1 The filter **Without details**, offered only when there is such a letter; prove with `web/test/paperwork.test.ts` `the_filter_is_offered_only_when_a_letter_has_no_details`.
- [x] 7.2 **Add details** on such a letter opens the form with its suggestions, **Save and next** goes on from the same place in the list, and the last one ends with "All done"; prove with `save_and_next_keeps_the_place`, `the_end_of_a_page_is_not_the_end_of_the_letters`, `the_last_letter_ends_with_all_done`, `closing_with_unsaved_values_asks_first`, an axe check, and the compact Files host test `letters_are_described_on_a_phone`.
- [x] 7.3 The guide, with a picture from synthetic data. Measure the start size of Files.
