# Tasks

Each group is one pull request under about 500 changed lines, in this order of value. Each task names the test that fails first. Groups 1, 2, 4 and 5 do not depend on each other.

## 1. iPhone photos and text files open (scope `files`)

A member opens an iPhone photo, a CSV or a settings file in the browser and in Hub. The photo uses the small picture that exists.

- [x] 1.1 Show HEIC and HEIF through the existing preview route, with its waiting, missing and denied answers, for members only; prove with `web/test/known-types.test.ts` `an_iphone_photo_opens_as_a_picture`, `a_picture_still_being_made_is_asked_for_again`, `without_access_there_is_no_picture` and `a_guest_still_gets_the_download`.
- [x] 1.2 Choose text formats by extension, then type, and show them as text up to 1 MiB; prove with `a_csv_with_a_spreadsheet_type_opens_as_text`, `a_typescript_file_is_no_video`, `markup_in_json_is_shown_as_typed` and `svg_and_html_stay_downloads`.
- [x] 1.3 Tell a recording the browser cannot decode from a lost connection; prove with `an_undecodable_film_offers_the_download` and `a_lost_connection_offers_a_retry`.
- [ ] 1.4 Open a two-page PDF in Safari on the iPhone simulator, and in Safari and Firefox on a computer. Where pages are missing, offer the download; prove with `a_browser_that_shows_one_page_gets_the_download` and record the versions checked in the pull request.
- [x] 1.5 Update `docs/files-previews.md` and its picture, amend `files` "Open with", and run the Files web tests and the `verify` skill.

## 2. Open files in the system viewer on iPhone and iPad (scope `app-files`)

A member reads a PDF or a letter inside Hub.

- [ ] 2.1 Add the optional `objects.preview` to the web contract (1.6.0), the bridge and the host page, with one request at a time; prove with `clients/packages/stube_module/test/module_bridge_preview_test.dart` `preview_passes_only_a_global_id`, `preview_is_absent_without_a_viewer` and the contract's conformance and version tests.
- [ ] 2.2 Read the file into a private directory, refuse types outside the host's list and delete the copy in every case, sharing the code of `ObjectSaver`; prove with `object_previewer_test.dart` beside it: `closing_the_viewer_deletes_the_copy`, `revoked_access_opens_no_viewer`, `an_html_file_is_refused_unread`, `signing_out_closes_the_viewer` and `a_leftover_copy_is_deleted_at_start`.
- [ ] 2.3 Show the system viewer without editing in the iOS runner; prove with a runner test `preview_reports_when_it_closes`.
- [ ] 2.4 Show **Open** in the viewer where the host offers it; prove with `web/test/known-types.test.ts` `open_hands_the_file_to_the_host` and `an_unsupported_file_offers_the_download`.
- [ ] 2.5 On the iPhone and iPad simulators, open one synthetic file of each listed type. Keep OpenDocument, RAW and TIFF on the list only if they show. Record the results, update `docs/general-modules.md` and amend `mobile-apps`.

## 3. Open files in the system viewer on a Mac (scope `app-files`)

Requires: files-open-known-types group 2

- [ ] 3.1 Show the preview panel in the sandboxed macOS runner and report when it closes; prove with a runner test `the_panel_reports_when_it_closes` and `signing_out_closes_the_viewer` on the macOS host.
- [ ] 3.2 Open the same synthetic files on a Mac, set the Mac's list from what shows, and update the guide.

## 4. Sharp photos (scope `core`)

A member can read a sign in an iPhone photo.

- [ ] 4.1 A size on the SDK's thumbnail request, 2048 pixels and up to 4 MiB in the service; prove with `a_large_preview_is_separate_from_the_small_one`, `a_large_preview_has_no_metadata`, `new_content_removes_both_sizes` and `another_household_has_no_large_preview`.
- [ ] 4.2 `size=large` on the Files route; prove with `tests/thumbnail.rs` `a_viewer_gets_the_large_preview`, `an_unknown_size_is_a_validation_problem`, `without_view_the_large_preview_is_not_found` and `an_ended_share_ends_the_large_preview`.
- [ ] 4.3 The viewer asks for the large picture; prove with `web/test/known-types.test.ts` `the_viewer_asks_for_the_large_picture_and_the_list_does_not`.
- [ ] 4.4 Measure time, memory and size on ten public photos and record them in design D5. Amend `shared-thumbnails`, run `make api-client` and `make semver`, update the `stube-module` skill, and run the `verify` skill.

## 5. The text of letters through REST and MCP (scope `files`)

A member's assistant can answer a question about a DOCX or ODT letter. `household-paperwork` group 5 uses the same reader for search (design D4).

- [x] 5.1 The confined reader for DOCX and ODT with its limits; prove with `reads_headings_paragraphs_and_lists`, `a_zip_bomb_stops_at_the_limit`, `an_outside_link_is_not_followed` and `a_document_type_declaration_is_refused`.
- [x] 5.2 `GET /files/{id}/text` and `files_read_text` from one service; prove with `text_rest_mcp_parity`, `without_view_no_reader_starts`, `a_share_link_gets_no_text`, `a_protected_file_has_no_text`, `a_second_reader_waits_its_turn` and `leaving_stops_the_reader`.
- [x] 5.3 Put the reader in the server image, run `make api-client` and `make deploy-check`, and add a check to the `verify` skill.

## 6. Read letters on the web (scope `files`)

Requires: files-open-known-types group 5

- [x] 6.1 Show the text with shared components and the note about layout; prove with `web/test/document-text.test.ts` `a_letter_is_read_in_order`, `a_long_letter_says_it_was_cut`, `no_text_offers_the_download`, `without_access_nothing_is_shown` and an axe check.
- [x] 6.2 Update `docs/files-previews.md` with a picture from synthetic data and run the `verify` skill.

## 7. Spreadsheets, presentations and tables (scope `files`)

Two pull requests: 7.1, which needs group 5 and `household-paperwork` group 5, and 7.2, which needs group 6. Requires: files-open-known-types group 6

- [x] 7.1 Read XLSX, ODS, PPTX and ODP, for the text and for search; prove with `each_sheet_keeps_its_name_and_values`, `a_formula_shows_its_stored_value`, `a_date_is_a_date_and_not_its_number`, `a_sheet_or_slide_elsewhere_is_not_loaded`, `slides_are_read_in_order` and `a_huge_sheet_is_cut_and_says_so`.
- [ ] 7.2 Show sheets and CSV files in the shared table, with the source text as the fallback for a CSV that cannot be read; prove with `web/test/document-text.test.ts` `a_spreadsheet_shows_its_sheets`, `a_csv_with_quotes_and_semicolons_is_a_table` and `a_cell_with_markup_is_text`.

## 8. First pages of PDFs in lists (scope `core`)

A member finds the right scan without opening each one.

- [x] 8.1 The PDF recipe in the thumbnail service; prove with `the_first_page_is_the_preview`, `a_broken_pdf_keeps_its_icon` and `a_member_without_view_queues_nothing`.
- [x] 8.2 Ask for them in the web list; prove with `web/test/previews.test.ts` `a_pdf_row_asks_for_its_first_page`. Update the guide picture and amend `shared-thumbnails`.

## 9. Pictures of videos in lists (scope `core`)

Requires: files-open-known-types group 8

- [ ] 9.1 The video recipe; prove with `a_video_shows_a_frame`, `a_file_without_a_picture_track_keeps_its_icon`, `a_long_video_is_not_read_to_its_end` and `a_member_without_view_queues_nothing`.
- [ ] 9.2 Ask for them in the web list; prove with `web/test/previews.test.ts` `a_video_row_asks_for_its_picture`.

## 10. iPhone photos for guests (scope `files`)

Requires: files-open-known-types group 4

Approved. Starts once its rules are agreed with the work on the share page (design D7).

- [ ] 10.1 Let a view link ask for the large picture of a file below it, with the shared limit; prove with `a_guest_sees_a_photo_below_the_link`, `a_guest_gets_no_picture_outside_the_link`, `an_upload_link_gets_no_picture`, `an_ended_link_gets_no_picture` and `waiting_guests_do_not_hold_up_a_member`.
- [ ] 10.2 Show it on the share page; prove with `web/test/link-mode.test.ts` `a_guest_opens_an_iphone_photo` and `a_guest_still_downloads_a_pdf`. Amend `shared-thumbnails` and run the `verify` skill.
