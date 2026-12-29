# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes are estimates without generated files. Each task starts with the failing tests it names. All data is synthetic. Every group runs its focused checks and the `verify` skill, and passes every applicable required CI check.

## 1. Every result says what it is and opens

About 130 lines. Scope `ui`. A member sees on both clients that a note is a note, and reads in the guide what search finds. Playlists are left out: no route or tool makes one yet, and Music has no page for one. They get one when Music gets playlists (`music` groups 16 and 17).

- [x] 1.1 Call a `.md` or `.markdown` result **Note** in the launcher and in Hub, and open it in Files; prove with `web/shell/test/browser/launcher.test.ts` `a_note_is_called_a_note_and_opens` and `photos_tab_test.dart` `search_opens_a_note` and `search_note_denied_on_open`.
- [x] 1.2 Say in the search guide what is found and what is not, with events and contacts named as missing.

## 2. The core keeps other people's items out of a search

Three stacked pull requests: the contract, the query and the removal. Scope `core`. Requires: search-everywhere group 1 ("Every result says what it is and opens"). Removes the privacy risk that blocks groups 3 and 5. It stops at the contract and uses a test module; no person sees a change.

- [x] 2.1 The two columns, `SearchSource::audience` and `IndexDocument::audience`; prove with `stube-sdk` `a_source_with_an_audience_refuses_a_document_without_one`, `an_audience_of_another_module_is_refused` and the WIT test.
- [x] 2.2 The audience in every statement; prove with `stube-search` `another_members_items_take_no_place_in_the_window` (600 hidden matches beside one visible), `facets_snippets_near_titles_and_browse_leave_them_out`, `page_and_cursor_are_the_same_with_and_without_hidden_items`, `every_statement_on_documents_names_the_audience`, `an_engine_error_shows_less_and_not_more` and `an_unknown_collection_type_is_skipped_and_later_items_are_indexed`, which writes to an added calendar beside a private one and finds that the write succeeds, the queue is empty and nothing is tried again, and `a_document_without_its_audience_is_found_by_nobody`.
- [x] 2.3 Removal in the caller's transaction, by item and by collection; prove with `a_removed_item_is_gone_when_the_transaction_ends`, `a_document_being_written_is_removed_too`, `an_item_saved_while_its_collection_goes_is_not_indexed`, `a_reindex_does_not_bring_back_a_removed_collection` and `a_restored_collection_is_indexed_again`.
- [x] 2.4 Vectors and waiting entries go with the document, and a new audience ends the old one; prove with `no_vector_outlives_its_document` (by item, by collection and after a rewrite without vectors), `a_removed_collection_leaves_nothing_waiting`, `a_new_audience_hides_the_old_document_at_once` and `a_document_waiting_with_the_old_audience_does_not_return` (the queue holds the entry while the move commits).
- [x] 2.5 Update `search-and-activity` design D1 and D5, `member-calendars` decision 1, and the `stube-module` and `stube-core-extension` skills.

## 3. Find a contact

Two stacked pull requests: the server, then the web and the guide. Scope `contacts`. Requires: search-everywhere group 2 ("The core keeps other people's items out of a search"). A member finds a person from the launcher or through an assistant, and opens the contact on the web.

- [x] 3.1 The migration, the source and the summaries of `contacts/card`; prove with a new `server/crates/stube/tests/contact_search.rs`: `a_contact_is_found_by_name_company_number_and_note`, `existing_contacts_are_found_after_the_upgrade`, `a_changed_or_deleted_contact_follows` and `rest_and_mcp_find_the_same_contacts`.
- [x] 3.2 Nobody else learns of a private contact; prove with `owner_and_admin_find_no_private_contact_in_search` (results, facets, snippets, page size and cursor compared with a household without it), `a_guest_finds_only_their_own`, `without_contacts_read_nothing_is_found`, `a_contact_moved_to_private_is_gone_at_once`, `a_removed_member_finds_nothing`, `the_log_holds_no_name_or_query` and `the_audit_does_not_change`. Change `private_write_leaves_no_event_activity_or_search_document` to `private_write_leaves_no_event_or_activity_and_one_search_document`.
- [x] 3.3 Open the contact from the launcher by its ID, with the book in words; prove with `launcher.test.ts` `a_contact_shows_its_book_and_opens` and Contacts' web test `a_link_to_a_foreign_and_to_a_deleted_contact_say_the_same`.
- [x] 3.4 Amend `member-address-books` and the texts of `member-calendars` decision 3 that both share. Say in the contacts guide who finds what, and that the server keeps a copy for search.

## 4. Find a contact in Hub

About 200 lines. Scope `ui`. Requires: search-everywhere group 3 ("Find a contact").

- [x] 4.1 Open a contact inside Hub, and name Contacts among the places that are searched; prove with `photos_tab_test.dart` `search_opens_a_contact`, `search_contact_denied_on_open`, `search_refresh_denied_drops_contacts` and `search_names_contacts_only_when_the_household_has_it`.
- [x] 4.2 Update the Hub guide with a picture from synthetic data.

## 5. Find an event

About 490 lines. Scope `server`. Requires: search-everywhere group 3 ("Find a contact"). A member finds an event from the launcher or through an assistant, and sees its day and calendar.

- [x] 5.1 The migration, the source and the summaries of `calendar/event`; prove with a new `server/crates/stube/tests/calendar_search.rs`: `an_event_is_found_by_title_place_and_note`, `a_repeating_event_shows_its_next_day`, `existing_events_are_found_after_the_upgrade`, `an_import_is_found`, `a_change_from_a_phone_is_found` and `rest_and_mcp_find_the_same_events`. Record the time to index 20,000 events: 33 seconds after an import and 28 seconds in an index run, with a debug build on a shared machine.
- [x] 5.2 Nobody else learns of a private event; prove with the cases of 3.2 for events, and with `an_event_moved_to_private_is_gone_at_once`, `when_the_owner_leaves_nobody_finds_it_and_a_return_brings_it_back` and `after_thirty_days_or_with_the_account_nothing_is_left_in_the_search_tables`.
- [x] 5.3 Name `calendar/added` as an audience too, since `several-calendars` has added and deleted calendars; prove with `a_deleted_calendar_is_not_found` and `a_restored_calendar_is_found_by_its_owner_only`. Calendar then has no type that search does not know. That a write in one still succeeds is proven in the core, by `an_unknown_collection_type_is_skipped_and_later_items_are_indexed`. Whichever lands second, this or the group of `several-calendars` that shares calendars, adds `an_ended_share_ends_the_match_at_once`.
- [x] 5.4 Amend `member-calendars` decisions 2 to 5 and its requirement "Only the owner reads a private calendar". Say in the calendar guide who finds what.

## 6. Open an event on the web and in Hub

Two stacked pull requests: the web with its link, then Hub. Scope `ui`. Requires: search-everywhere group 5 ("Find an event"); search-everywhere group 4 ("Find a contact in Hub").

- [x] 6.1 The path of an event and a day in Calendar; prove with its web tests `a_link_opens_the_day_with_the_event_chosen`, `a_foreign_and_a_deleted_event_say_the_same`, `back_returns_to_the_month`, `a link opens in the view that was used last`, `a link to the weekend shows the whole week, for this visit only` and an axe check, and `launcher.test.ts` `an_event_shows_its_day_and_calendar_and_opens`.
- [x] 6.2 Open an event inside Hub; prove with `photos_tab_test.dart` `search_opens_an_event` and `search_event_denied_on_open`, and the compact Calendar host test `a_found_event_opens_on_a_phone`.
- [ ] 6.3 Show the whole outcome with two synthetic members on the web and in Hub, with one move to private between two searches, and record it in #1832. Update the guide and its picture.
